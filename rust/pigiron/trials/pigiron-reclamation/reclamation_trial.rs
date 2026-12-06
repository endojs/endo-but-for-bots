#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "native-finalization",
    feature = "conformance-cli"
))]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
    time::Instant,
};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteStore, SqliteWork},
    store::{
        Change, Head, NextHead, OutboundRecord, PointKey, Publication, Reconciliation, Space,
        StoreErrorKind, StoreGroup, FINALIZATION_CLEANUP_FORMAT,
    },
    vm::{
        create_finalization_registry_compartment, evaluate, run_cleanup_delivery, run_collection,
        CleanupDeliveryInput, CollectionInput, DeliveryProgress, Endowment, Evaluation,
    },
};
use rusqlite::{Connection, OpenFlags};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const BUDGET: u64 = 100_000_000;
const TAG: u32 = 69;
const CONSUMER: &[u8] = b"reclamation trial";
const SETUP: &str = r#"
    let released;
    const gate = new Promise(resolve => { released = resolve; });
    const liveView = new Uint8Array(new ArrayBuffer(8192));
    const alias = new Uint8Array(liveView.buffer, 4096, 1);
    liveView[4096] = 17;
    const map = new Map();
    let index, page, leftNode, rightNode, abandoned;
    const left = new WeakMap();
    const right = new WeakMap();
    const seedKey = {};
    const heldMap = new WeakMap();
    const heldSet = new WeakSet();
    let owner = new FinalizationRegistry(key => {
        emit(new Uint8Array([
            heldSet.has(key) ? 1 : 0, heldMap.get(key).mark,
            right.get(left.get(seedKey)).mark
        ]));
    });
    {
        const middle = {};
        left.set(seedKey, middle);
        right.set(middle, {mark: 29});
        const held = {};
        heldSet.add(held);
        heldMap.set(held, {mark: 23});
        owner.register({}, held);
    }
    async function wait(view) {
        await gate;
        emit(new Uint8Array([view[0], view === alias ? 1 : 0, map.size]));
    }
    wait(alias);
    emit(new Uint8Array([liveView.buffer === alias.buffer ? 1 : 0]));
"#;
// The reused scratch bindings release every temporary. No guest retains a
// Map iterator across clear, and both keys and values are primitive.
const CHURN: &str = r#"
    for (index = 0; index < 16; index++) {
        leftNode = {};
        rightNode = {};
        leftNode.trialCycle = rightNode;
        rightNode.trialCycle = leftNode;
        map.set(index, index + 1);
    }
    map.clear();
    abandoned = new Uint8Array(262144);
    for (page = 0; page < 64; page++) {
        abandoned[page * 4096 + 1] = 17;
    }
    index = page = leftNode = rightNode = abandoned = undefined;
    undefined;
"#;
const READ_MAP: &str = "map;";
const DROP_OWNER: &str = "owner = undefined; undefined;";
const RESUME: &str = "liveView[4096] = 43; released(0); undefined;";
const NEXT: &str = r#"
    map.set(9, 12);
    const iterator = map.entries();
    const entry = iterator.next().value;
    emit(new Uint8Array([entry[0], entry[1], alias[0]]));
    undefined;
"#;

fn open(path: &Path) -> SqliteStore {
    SqliteStore::open_finalization_registry(path).unwrap()
}

fn head(store: &SqliteStore) -> Head {
    store.snapshot().unwrap().unwrap()
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: CONSUMER.to_vec(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn script(group: &mut impl StoreGroup, source: &str) -> (Value, u64) {
    let (progress, value) = evaluate(group, 1, source, BUDGET).unwrap();
    let Some(Evaluation::Completed(value)) = value else {
        panic!("unexpected Script completion {value:?}");
    };
    (value, completed(progress))
}

fn completed(progress: DeliveryProgress) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("unexpected delivery result {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    assert_eq!(fuel.initial, fuel.remaining + fuel.consumed);
    fuel.consumed
}

fn batch(store: &SqliteStore, revision: &str) -> Vec<OutboundRecord> {
    store
        .batch(&head(store), revision)
        .unwrap()
        .unwrap_or_default()
}

fn assert_output(store: &SqliteStore, revision: &str, bytes: &[u8]) -> Vec<OutboundRecord> {
    let batch = batch(store, revision);
    assert_eq!(
        batch,
        vec![OutboundRecord {
            revision: revision.to_owned(),
            ordinal: 0,
            tag: TAG,
            payload: bytes.to_vec(),
        }]
    );
    batch
}

fn seed(path: &Path) -> [u8; 8] {
    let store = open(path);
    let mut group = store.begin(None).unwrap();
    create_finalization_registry_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, CHURN, READ_MAP, DROP_OWNER, RESUME, NEXT] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    script(&mut group, SETUP);
    let (Value::Object(map), _) = script(&mut group, READ_MAP) else {
        panic!("expected Map identity");
    };
    publish(group, "seed");
    assert_output(&store, "seed", &[1]);
    map.to_bytes()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Size {
    rows: usize,
    bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Sample {
    heap: Rows,
    execution: Size,
    weak: Size,
    finalization: Size,
}

type Rows = BTreeMap<Vec<u8>, Vec<u8>>;

fn reader(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn sample(path: &Path) -> Sample {
    let db = reader(path);
    let mut statement = db
        .prepare(
            "SELECT key, value FROM pigiron_record WHERE space = 1
         UNION ALL SELECT key, value FROM pigiron_collection WHERE space = 1",
        )
        .unwrap();
    let heap = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<Rows>>()
        .unwrap();
    let size = |sql: &str| {
        db.query_row(sql, [], |row| {
            Ok(Size {
                rows: row.get(0)?,
                bytes: row.get(1)?,
            })
        })
        .unwrap()
    };
    Sample {
        heap,
        execution: size(
            "SELECT count(*), coalesce(sum(length(key) + length(value)), 0)
             FROM pigiron_record WHERE space = 3",
        ),
        weak: size(
            "SELECT count(*), coalesce(sum(length(key) + length(value)), 0)
             FROM (SELECT key, value FROM pigiron_weak_membership
                   UNION ALL SELECT key, value FROM pigiron_weak_value)",
        ),
        finalization: size(
            "SELECT count(*), coalesce(sum(length(key) + length(value)), 0)
             FROM (SELECT key, value FROM pigiron_finalization_cell
                   UNION ALL SELECT key, value FROM pigiron_finalization_held)",
        ),
    }
}

fn heap_size(heap: &Rows) -> Size {
    Size {
        rows: heap.len(),
        bytes: heap
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum(),
    }
}

#[derive(Debug)]
struct Plan {
    rows: Rows,
    histogram: BTreeMap<u8, usize>,
}

// Fixture oracle: admitted Script uses precisely these object shapes, with no
// escape path. This uses neither unreached native marks nor arbitrary dead rows
// as deletion authority. The guard below closes all selected owners by family.
fn plan(before: &Sample, after: &Sample, map: &[u8; 8]) -> Plan {
    let new: Rows = after
        .heap
        .iter()
        .filter(|(key, _)| !before.heap.contains_key(*key))
        .map(|(key, bytes)| (key.clone(), bytes.clone()))
        .collect();
    let marker: Vec<_> = "trialCycle"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let cycles: BTreeSet<_> = new
        .keys()
        .filter_map(|key| {
            (key.first() == Some(&2) && key.get(9..) == Some(marker.as_slice()))
                .then(|| key[1..9].to_vec())
        })
        .collect();
    assert_eq!(cycles.len(), 32);
    let property = |owner: &[u8]| [&[2], owner, marker.as_slice()].concat();
    for owner in &cycles {
        let target = &new[&property(owner)];
        assert_eq!(target.len(), 9);
        assert_eq!(target[0], 6);
        assert_ne!(&target[1..], owner);
        assert!(cycles.contains(&target[1..]));
        assert_eq!(
            new[&property(&target[1..])],
            [&[6], owner.as_slice()].concat()
        );
    }
    let page_owners: BTreeSet<_> = new
        .keys()
        .filter_map(|key| (key.first() == Some(&5)).then(|| key[1..9].to_vec()))
        .collect();
    assert_eq!(page_owners.len(), 1);
    let backing = page_owners.first().unwrap();
    let views: Vec<_> = new
        .iter()
        .filter(|(key, value)| {
            key.first() == Some(&1)
                && value.first() == Some(&5)
                && value.get(1..9) == Some(backing.as_slice())
        })
        .collect();
    assert_eq!(views.len(), 1);
    assert_eq!(new[&[&[1], backing.as_slice()].concat()], [6, 0, 4, 0, 0]);
    let dead_view = views[0].0[1..9].to_vec();
    let map_header = after.heap.get(&[&[1], map.as_slice()].concat()).unwrap();
    assert_eq!(map_header[0], 2);
    assert_eq!(u64::from_be_bytes(map_header[1..9].try_into().unwrap()), 0);
    let first = u64::from_be_bytes(map_header[17..25].try_into().unwrap());

    let mut rows = Rows::new();
    let mut histogram = BTreeMap::new();
    for (key, value) in new {
        let tag = key[0];
        let owner = &key[1..9];
        if cycles.contains(owner) {
            assert!(
                matches!(tag, 1 | 2 | 10 | 11 | 12 | 22),
                "unexpected cycle tag {tag}"
            );
        } else if page_owners.contains(owner) {
            assert!(matches!(tag, 1 | 5));
        } else if owner == dead_view {
            assert_eq!(tag, 1);
        } else if owner == map && matches!(tag, 3 | 4 | 0x12) {
            let generation = u64::from_be_bytes(key[9..17].try_into().unwrap());
            assert!(generation < first);
        } else {
            continue;
        }
        *histogram.entry(tag).or_insert(0) += 1;
        rows.insert(key, value);
    }
    assert_eq!(histogram[&1], 34);
    for tag in [2, 10, 11, 12, 22] {
        assert_eq!(histogram[&tag], 32);
    }
    assert_eq!(histogram[&3], 16);
    assert_eq!(histogram[&4], 16);
    assert_eq!(histogram[&5], 64);
    for (page, (key, value)) in rows.iter().filter(|(key, _)| key[0] == 5).enumerate() {
        assert_eq!(key[9..], u32::try_from(page).unwrap().to_be_bytes());
        assert_eq!(value.len(), 4096);
        assert_eq!(value[1], 17);
    }
    assert!(histogram[&0x12] > 0);
    assert_eq!(before.weak, after.weak);
    assert_eq!(before.finalization, after.finalization);
    Plan { rows, histogram }
}

fn stage(group: &mut impl StoreGroup, rows: &Rows) {
    let changes: Vec<_> = rows
        .keys()
        .map(|key| {
            Change::Delete(PointKey {
                space: Space::Heap,
                key: key.clone(),
            })
        })
        .collect();
    group.stage_group(&changes).unwrap();
}

fn cleanup(path: &Path, plan: &Plan, expected: &Head, revision: &str) -> SqliteWork {
    let store = open(path);
    assert_eq!(head(&store), *expected);
    let before = store.work();
    let mut group = store.begin(Some(expected.revision.as_str())).unwrap();
    stage(&mut group, &plan.rows);
    assert_eq!(head(&store), *expected);
    publish(group, revision);
    let after = store.work();
    let now = head(&store);
    assert_eq!(now.frontier, expected.frontier);
    assert_eq!(now.consumer, expected.consumer);
    assert_eq!(now.format_version, expected.format_version);
    assert!(batch(&store, revision).is_empty());
    assert_output(&store, "seed", &[1]);
    SqliteWork {
        read_records: after.read_records - before.read_records,
        read_bytes: after.read_bytes - before.read_bytes,
        written_records: after.written_records - before.written_records,
        written_bytes: after.written_bytes - before.written_bytes,
        vm_steps: after.vm_steps - before.vm_steps,
        fullscan_steps: after.fullscan_steps - before.fullscan_steps,
    }
}

#[derive(Debug)]
struct Disk {
    pages: u64,
    free: u64,
    wal: u64,
}

fn disk(path: &Path, truncate: bool) -> Disk {
    let db = Connection::open(path).unwrap();
    if truncate {
        let (status, _, _): (u32, u32, u32) = db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!(status, 0);
    }
    let mut wal_path = path.as_os_str().to_owned();
    wal_path.push("-wal");
    let wal = fs::metadata(wal_path).map(|meta| meta.len()).unwrap_or(0);
    let pragma = |name| db.pragma_query_value(None, name, |r| r.get(0)).unwrap();
    assert_eq!(pragma("page_size"), 4096);
    Disk {
        pages: pragma("page_count"),
        free: pragma("freelist_count"),
        wal,
    }
}

fn integrity(path: &Path) {
    let db = reader(path);
    let result: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(result, "ok");
}

fn output_db(path: &Path) -> PathBuf {
    let mut candidate = path.to_owned();
    candidate.set_extension("plan.sqlite");
    candidate
}

fn child(path: &Path, plan: &Plan, expected: &Head, revision: &str, commit: bool) {
    let location = output_db(path);
    let mut scratch = Connection::open(&location).unwrap();
    let tx = scratch.transaction().unwrap();
    tx.execute(
        "CREATE TABLE expected (key BLOB PRIMARY KEY, value BLOB) STRICT",
        [],
    )
    .unwrap();
    for (key, value) in &plan.rows {
        tx.execute("INSERT INTO expected VALUES (?1, ?2)", (key, value))
            .unwrap();
    }
    tx.commit().unwrap();
    let bytes = fs::metadata(&location).unwrap().len();
    drop(scratch);

    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "interrupted_reclamation_child",
            "--nocapture",
        ])
        .arg("--test-threads=1")
        .env("PI_RECLAIM_CHILD_PATH", path)
        .env("PI_RECLAIM_CHILD_BEFORE", &expected.revision)
        .env("PI_RECLAIM_CHILD_AFTER", revision)
        .env("PI_RECLAIM_CHILD_COMMIT", if commit { "yes" } else { "no" })
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(if commit { 72 } else { 71 }));
    fs::remove_file(location).unwrap();
    println!("interrupt after_commit={commit} private_plan_sqlite_bytes={bytes}");
}

#[test]
#[ignore = "entry point for process exit with a staged or committed SQLite writer"]
fn interrupted_reclamation_child() {
    let path = PathBuf::from(std::env::var_os("PI_RECLAIM_CHILD_PATH").unwrap());
    let before = std::env::var("PI_RECLAIM_CHILD_BEFORE").unwrap();
    let after = std::env::var("PI_RECLAIM_CHILD_AFTER").unwrap();
    let commit = std::env::var("PI_RECLAIM_CHILD_COMMIT").unwrap() == "yes";
    let scratch = reader(&output_db(&path));
    let mut statement = scratch.prepare("SELECT key, value FROM expected").unwrap();
    let rows: Rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let store = open(&path);
    let expected = head(&store);
    assert_eq!(expected.revision, before);
    // Check exact contents in the point reader before submitting anything.
    let keys: Vec<_> = rows
        .keys()
        .map(|key| PointKey {
            space: Space::Heap,
            key: key.clone(),
        })
        .collect();
    let check = store.read(&expected, &keys).unwrap();
    assert!(check
        .iter()
        .zip(rows.values())
        .all(|(actual, value)| actual.as_ref() == Some(value)));

    let mut group = store.begin(Some(&before)).unwrap();
    stage(&mut group, &rows);
    assert_eq!(head(&store), expected);
    if commit {
        publish(group, &after);
        process::exit(72);
    }
    // Skip Rust destructors to exercise SQLite recovery.
    process::exit(71);
}

fn gc(path: &Path, budget: u64, revision: Option<&str>) -> (DeliveryProgress, SqliteWork, u128) {
    let store = open(path);
    let before = head(&store);
    let mut group = store.begin(Some(&before.revision)).unwrap();
    let start = Instant::now();
    let progress = run_collection(&mut group, CollectionInput, budget).unwrap();
    let elapsed = start.elapsed().as_micros();
    let work = store.work();
    if let Some(revision) = revision {
        assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
        publish(group, revision);
    } else {
        group.discard().unwrap();
        assert_eq!(head(&store), before);
    }
    (progress, work, elapsed)
}

fn exhausted(progress: DeliveryProgress) -> u64 {
    let DeliveryProgress::FuelExhausted { fuel } = progress else {
        panic!("expected exhaustion, got {progress:?}");
    };
    fuel.remaining
}

fn close_history(
    path: &Path,
    map: &[u8; 8],
    sweep: bool,
) -> (u64, u64, u64, Vec<OutboundRecord>, Vec<OutboundRecord>) {
    // These separate reopen boundaries preserve pending eligibility, then
    // cleanup can still reach its held key after the registry loses its root.
    {
        let store = open(path);
        let mut group = store.begin(Some("second-gc")).unwrap();
        script(&mut group, DROP_OWNER);
        publish(group, "orphan-eligible");
    }
    let before = sample(path);
    let (orphan_head, _) = churn(path, "orphan-churn");
    let dirty = sample(path);
    let selection = plan(&before, &dirty, map);
    if sweep {
        cleanup(path, &selection, &orphan_head, "orphan-sweep");
        let after = sample(path);
        assert_eq!(before.weak, after.weak);
        assert_eq!(before.finalization, after.finalization);
    }
    let current = if sweep {
        "orphan-sweep"
    } else {
        "orphan-churn"
    };
    let cleanup_fuel = {
        let store = open(path);
        let mut group = store.begin(Some(current)).unwrap();
        let input = CleanupDeliveryInput { callback_limit: 1 };
        let fuel = completed(run_cleanup_delivery(&mut group, input, BUDGET).unwrap());
        group.discard().unwrap();

        let mut group = store.begin(Some(current)).unwrap();
        let remaining = exhausted(run_cleanup_delivery(&mut group, input, fuel - 1).unwrap());
        assert!(remaining < fuel);
        assert!(batch(&store, "callback").is_empty());
        assert_eq!(
            completed(run_cleanup_delivery(&mut group, input, fuel).unwrap()),
            fuel
        );
        publish(group, "callback");
        fuel
    };
    let store = open(path);
    let callback = assert_output(&store, "callback", &[1, 23, 29]);
    let mut group = store.begin(Some("callback")).unwrap();
    let (_, resume_fuel) = script(&mut group, RESUME);
    let (_, next_fuel) = script(&mut group, NEXT);
    publish(group, "resumed");
    let resumed = batch(&store, "resumed");
    assert_eq!(
        resumed
            .iter()
            .map(|record| record.payload.as_slice())
            .collect::<Vec<_>>(),
        [&[43, 1, 0][..], &[9, 12, 43][..]]
    );
    (cleanup_fuel, resume_fuel, next_fuel, callback, resumed)
}

fn churn(path: &Path, revision: &str) -> (Head, u64) {
    let store = open(path);
    let before = head(&store);
    let mut group = store.begin(Some(&before.revision)).unwrap();
    let (_, fuel) = script(&mut group, CHURN);
    publish(group, revision);
    let after = head(&store);
    let stale = store.begin(Some(&before.revision));
    assert!(matches!(stale, Err(error) if error.kind == StoreErrorKind::Conflict));
    (after, fuel)
}

#[test]
fn native_reclamation_trial() {
    let parent =
        PathBuf::from(std::env::var_os("PI_RECLAIM_SCRATCH").expect("supply a scratch dir"));
    let scratch = parent.join(format!("reclamation-{}", process::id()));
    fs::create_dir(&scratch).unwrap();
    let retained = scratch.join("retained.sqlite");
    let swept = scratch.join("swept.sqlite");
    let map = seed(&retained);
    disk(&retained, true);
    fs::copy(&retained, &swept).unwrap();
    let baseline = sample(&retained);
    println!(
        "SQLite {} scratch={} seed {:?} disk {:?}",
        rusqlite::version(),
        scratch.display(),
        heap_size(&baseline.heap),
        disk(&retained, true)
    );

    for round in 1..=8 {
        let before = sample(&swept);
        let delivery = format!("churn-{round}");
        let revision = format!("sweep-{round}");
        let (retained_head, retained_fuel) = churn(&retained, &delivery);
        let (before_sweep, swept_fuel) = churn(&swept, &delivery);
        assert_eq!(retained_head, before_sweep);
        assert_eq!(retained_fuel, swept_fuel);
        let dirty = sample(&swept);
        let plan_start = Instant::now();
        let plan = plan(&before, &dirty, &map);
        let plan_us = plan_start.elapsed().as_micros();
        // Hold a connection open so closing the maintenance writer cannot
        // checkpoint and remove the WAL before it is measured.
        let wal_anchor = Connection::open(&swept).unwrap();
        let _: String = wal_anchor
            .query_row("SELECT revision FROM pigiron_meta", [], |row| row.get(0))
            .unwrap();
        let old_disk = disk(&swept, true);
        let start = Instant::now();
        if round == 1 {
            child(&swept, &plan, &before_sweep, &revision, false);
            let reopened = open(&swept);
            assert_eq!(head(&reopened), before_sweep);
            assert_eq!(sample(&swept), dirty);
            assert!(batch(&reopened, &revision).is_empty());
            integrity(&swept);
        }
        let work = if round == 2 {
            child(&swept, &plan, &before_sweep, &revision, true);
            let reopened = open(&swept);
            assert!(matches!(
                reopened.reconcile(Some(&before_sweep.revision), &revision, true),
                Reconciliation::Committed(_)
            ));
            None
        } else {
            Some(cleanup(&swept, &plan, &before_sweep, &revision))
        };
        let maintenance_us = start.elapsed().as_micros();
        let new_disk = disk(&swept, false);
        let clean = sample(&swept);
        let mut expected = dirty.clone();
        for (key, expected_value) in &plan.rows {
            assert_eq!(expected.heap.remove(key).as_ref(), Some(expected_value));
        }
        assert_eq!(clean, expected);
        assert_eq!(clean.heap.len(), baseline.heap.len());
        let reopened = open(&swept);
        let after = head(&reopened);
        assert_eq!(after.revision, revision);
        assert_eq!(after.frontier, before_sweep.frontier);
        assert_eq!(after.consumer, before_sweep.consumer);
        assert_eq!(after.format_version, before_sweep.format_version);
        assert!(batch(&reopened, &revision).is_empty());
        assert_output(&reopened, "seed", &[1]);
        drop(reopened);
        integrity(&swept);
        let retained_sample = sample(&retained);
        assert_eq!(retained_sample.execution, clean.execution);
        assert_eq!(retained_sample.weak, clean.weak);
        assert_eq!(retained_sample.finalization, clean.finalization);
        println!("round {round} churn_fuel={swept_fuel} removed={:?} selected_by_tag={:?}             retained_heap={:?} swept_heap={:?} execution={:?} weak={:?} finalization={:?}             disk_before={old_disk:?} disk_after={new_disk:?} retained_disk={:?}             plan_us={plan_us} maintenance_us={maintenance_us} maintenance_work={work:?}",
            heap_size(&plan.rows), plan.histogram, heap_size(&retained_sample.heap),
            heap_size(&clean.heap), clean.execution, clean.weak, clean.finalization,
            disk(&retained, true));
        assert!(new_disk.free > old_disk.free);
        assert!(new_disk.wal > 32);
        assert_eq!((new_disk.wal - 32) % (4096 + 24), 0);
        println!(
            "round {round} maintenance WAL frames={}",
            (new_disk.wal - 32) / (4096 + 24)
        );
        assert_eq!(new_disk.pages, old_disk.pages);
        disk(&swept, true);
        drop(wal_anchor);
    }

    let mut exact = Vec::new();
    for path in [&retained, &swept] {
        let (progress, work, elapsed) = gc(path, BUDGET, None);
        let spent = completed(progress);
        println!(
            "first GC exact {} fuel={spent} sqlite_work={work:?} gc_us={elapsed}",
            path.display()
        );
        exact.push(spent);
    }
    assert!(exact[0] > exact[1]);
    // Same starting guest history and same two grants on both arms.
    let remaining = exhausted(gc(&retained, exact[0] - 1, None).0);
    assert_eq!(completed(gc(&swept, exact[0] - 1, None).0), exact[1]);
    let swept_remaining = exhausted(gc(&swept, exact[1] - 1, None).0);
    let common_exact = completed(gc(&swept, exact[0], None).0);
    assert_eq!(common_exact, exact[1]);
    println!("paired first GC grant_exact={} swept_consumed={common_exact}         grant_short={} retained_exhausted_remaining={remaining} swept_quiescent={}         swept_own_short_remaining={swept_remaining}", exact[0], exact[0] - 1, exact[1]);
    for (path, fuel) in [&retained, &swept].into_iter().zip(exact) {
        assert_eq!(completed(gc(path, fuel, Some("first-gc")).0), fuel);
        let rows = sample(path);
        println!(
            "after first logical GC {} heap={:?} weak={:?} finalization={:?}",
            path.display(),
            heap_size(&rows.heap),
            rows.weak,
            rows.finalization
        );
        let second = completed(gc(path, BUDGET, None).0);
        let prior = exhausted(gc(path, second - 1, None).0);
        assert_eq!(completed(gc(path, second, Some("second-gc")).0), second);
        println!(
            "second GC {} exact={second} short_remaining={prior}",
            path.display()
        );
    }
    let retained_outcome = close_history(&retained, &map, false);
    let swept_outcome = close_history(&swept, &map, true);
    assert_eq!(retained_outcome, swept_outcome);
    println!("reopened callback/resume/next {swept_outcome:?}");
    assert_eq!(head(&open(&retained)), head(&open(&swept)));
}
