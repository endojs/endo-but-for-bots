#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        classify_point, InventoryBudget, InventoryProgress, PointEdge, PointKey, PointRole, Space,
        SqliteStore,
    },
    store::{Head, NextHead, Publication, StoreGroup, OBJECT_METHODS_FORMAT},
    vm::{create_object_methods_compartment, run_delivery, DeliveryProgress, Endowment},
};
use rusqlite::{Connection, OpenFlags};

const BUDGET: u64 = 100_000;
const TAG: u32 = 17;
const SETUP: &str = r#"
let resolveGate;
let gate = new Promise(function (resolve) { resolveGate = resolve; });
let count = 0;
let resumed = 0;
let keep = { mark: 7 };
let distinct = false;
function push(n) { emit(new Uint8Array([n])); }
function churn() {
    let local = {};
    let key = "field" + (distinct ? 100 + count : 100);
    let expected = count;
    local[key] = expected;
    let scratch = {};
    scratch.cycle = scratch;
    async function handler() {
        await gate;
        resumed += local[key] === expected ? 1 : 0;
    }
    handler();
    count += 1;
    if (count % 2 === 0) push(count);
}
"#;
const DISTINCT: &str = "distinct = true;";
const REUSE: &str = "distinct = false;";
const STEP: &str = "churn();";
const SETTLE: &str = "resolveGate(0); gate = null; resolveGate = null; push(resumed);";
const PROBE: &str = "push(keep.mark); push(count); push(resumed);";
const ROLLBACK: &str = "keep.mark = 99; push(99); while (true) {}";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "pigiron-history-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn db(&self) -> PathBuf {
        self.0.join("history.sqlite")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str) -> u64 {
    match run_delivery(group, 1, source, BUDGET).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel.consumed,
        other => panic!("unexpected delivery progress: {other:?}"),
    }
}

fn publish(store: &SqliteStore, group: impl StoreGroup, revision: &str, retire: &[String]) -> Head {
    match group.commit(
        NextHead {
            revision: revision.into(),
            format_version: OBJECT_METHODS_FORMAT.into(),
            consumer: Vec::new(),
        },
        retire,
    ) {
        Publication::Committed(checkpoint) => {
            let head = store.snapshot().unwrap().unwrap();
            assert_eq!(head.revision, checkpoint.revision);
            head
        }
        other => panic!("unexpected publication: {other:?}"),
    }
}

fn output(store: &SqliteStore, head: &Head) -> Vec<u8> {
    store
        .batch(head, &head.revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|record| {
            assert_eq!(record.tag, TAG);
            let [byte] = record.payload.as_slice() else {
                panic!("expected exactly one payload byte");
            };
            *byte
        })
        .collect()
}

fn seed(store: &SqliteStore, distinct: bool) -> Head {
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, DISTINCT, REUSE, STEP, SETTLE, PROBE, ROLLBACK] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::ObjectMethods).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::ObjectMethods).unwrap();
    }
    run(&mut group, SETUP);
    run(&mut group, if distinct { DISTINCT } else { REUSE });
    let head = publish(store, group, "setup", &[]);
    assert!(output(store, &head).is_empty());
    head
}

#[derive(Debug, Eq, PartialEq)]
struct Records {
    heap: (u64, u64),
    execution: (u64, u64),
    outbox: (u64, u64),
    scratch_cycles: u64,
    captured_fields: u64,
    active_frames: u64,
}

fn records(path: &Path) -> Records {
    // Observations happen after the measured publication on a read-only handle.
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let sum = |space: u8| {
        connection
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(length(key) + length(value)), 0)
                 FROM pigiron_record WHERE space = ?1",
                [space],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    let outbox = connection
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(payload)), 0) FROM pigiron_outbox",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    // The ordinary property key is a descriptor tag, object ID and UTF-16BE name.
    let scratch_cycles = connection
        .query_row(
            "SELECT COUNT(*) FROM pigiron_record
             WHERE space = 1 AND substr(key, 1, 1) = x'02'
             AND substr(key, 10) = x'006300790063006c0065'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let captured_fields = connection
        .query_row(
            "SELECT COUNT(*) FROM pigiron_record
             WHERE space = 1 AND substr(key, 1, 1) = x'02'
             AND substr(key, 10, 10) = x'006600690065006c0064'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let active_frames = connection
        .query_row(
            "SELECT COUNT(*) FROM pigiron_record
             WHERE space = 0 AND substr(key, 1, 13) = CAST('script-async/' AS BLOB)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    Records {
        heap: sum(1),
        execution: sum(3),
        outbox,
        scratch_cycles,
        captured_fields,
        active_frames,
    }
}

fn settle(store: &SqliteStore, before: &Head) -> (u64, u64, Vec<u8>) {
    let mut group = store.begin(Some(&before.revision)).unwrap();
    let settlement = run(&mut group, SETTLE);
    let probe = run(&mut group, PROBE);
    assert_eq!(store.snapshot().unwrap().as_ref(), Some(before));
    let head = publish(
        store,
        group,
        "settled",
        std::slice::from_ref(&before.revision),
    );
    (settlement, probe, output(store, &head))
}

#[test]
#[ignore = "fresh process entry point"]
fn reopen_workload_child() {
    let path = std::env::var_os("PIGIRON_WORKLOAD_HISTORY_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    println!("REOPEN {:?}", settle(&store, &before));
}

#[derive(Debug, PartialEq, Eq)]
struct ResultSummary {
    setup: Records,
    pending: Records,
    settled: Records,
    step_fuel: Vec<u64>,
    settlement: String,
}

fn measure(count: u8, distinct: bool, grouped: bool, cold: bool) -> ResultSummary {
    let scratch = Scratch::new();
    let path = scratch.db();
    let store = SqliteStore::open(&path).unwrap();
    let mut head = seed(&store, distinct);
    let setup = records(&path);
    let mut outputs = Vec::new();
    let mut fuels = Vec::new();
    let mut attempts = 0;
    let mut published = 0;
    let mut rollbacks = 0;
    let start = Instant::now();
    let mut staged_records = 0;
    let mut staged_bytes = 0;
    let mut publication_records = 0;
    let mut publication_bytes = 0;
    let group_size = if grouped { count } else { 1 };
    for first in (0..count).step_by(usize::from(group_size)) {
        let before_work = store.work();
        let mut group = store.begin(Some(&head.revision)).unwrap();
        for _ in 0..group_size {
            attempts += 1;
            fuels.push(run(&mut group, STEP));
            if rollbacks == 0 {
                attempts += 1;
                assert!(matches!(
                    run_delivery(&mut group, 1, ROLLBACK, 300).unwrap(),
                    DeliveryProgress::FuelExhausted { .. }
                ));
                rollbacks += 1;
            }
        }
        assert_eq!(store.snapshot().unwrap().as_ref(), Some(&head));
        let before_commit = store.work();
        staged_records += before_commit.written_records - before_work.written_records;
        staged_bytes += before_commit.written_bytes - before_work.written_bytes;
        head = publish(
            &store,
            group,
            &format!("history-{}", first + group_size),
            &[head.revision],
        );
        let after_commit = store.work();
        publication_records += after_commit.written_records - before_commit.written_records;
        publication_bytes += after_commit.written_bytes - before_commit.written_bytes;
        published += 1;
        outputs.extend(output(&store, &head));
    }
    let elapsed_us = start.elapsed().as_micros();
    assert_eq!(attempts - rollbacks, usize::from(count));
    assert_eq!(published, usize::from(count / group_size));
    assert_eq!(head.frontier, (u64::from(count) + 2).to_string());
    assert_eq!(outputs, (2..=count).step_by(2).collect::<Vec<_>>());
    let pending = records(&path);
    assert_eq!(
        pending.outbox,
        if grouped {
            (u64::from(count / 2), u64::from(count / 2))
        } else {
            (1, 1)
        }
    );

    let expected_bytes = vec![0, 7, count, count];
    let settlement = if cold {
        drop(store);
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "reopen_workload_child",
                "--nocapture",
            ])
            .env("PIGIRON_WORKLOAD_HISTORY_DB", &path)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(output.status.success(), "{stdout}\n{:?}", output.stderr);
        stdout
            .lines()
            .find_map(|line| line.strip_prefix("REOPEN "))
            .unwrap()
            .to_owned()
    } else {
        let observed = settle(&store, &head);
        assert_eq!(observed.2, expected_bytes);
        format!("{observed:?}")
    };
    let store = SqliteStore::open(&path).unwrap();
    let final_head = store.snapshot().unwrap().unwrap();
    assert_eq!(final_head.frontier, (u64::from(count) + 4).to_string());
    assert_eq!(output(&store, &final_head), expected_bytes);
    let settled = records(&path);
    assert_eq!(settled.outbox, (4, 4));
    assert_eq!(pending.active_frames, u64::from(count));
    assert_eq!(settled.active_frames, 0);

    println!(
        "HISTORY count={count} distinct={distinct} group={group_size} cold={cold} \
         attempts={attempts} quiescent={} rolled_back={rollbacks} publications={published} \
         durable={} released={} staged_records={staged_records} staged_bytes={staged_bytes} \
        publication_records={publication_records} publication_bytes={publication_bytes} \
        fresh_process_resumes={} unresolved_publications=0 elapsed_us={elapsed_us} fuel_first_two={:?} \
         setup={setup:?} pending={pending:?} settled={settled:?} settlement={settlement}",
        attempts - rollbacks,
        count,
        outputs.len(),
        usize::from(cold),
        &fuels[..2],
    );
    ResultSummary {
        setup,
        pending,
        settled,
        step_fuel: fuels,
        settlement,
    }
}

#[test]
fn native_history_and_publication_baseline() {
    println!("SQLite {}", rusqlite::version());
    for distinct in [false, true] {
        let short = measure(8, distinct, true, false);
        let long = measure(16, distinct, true, true);
        let warm = measure(16, distinct, true, false);
        let immediate = measure(16, distinct, false, false);
        assert_eq!(long, warm);
        assert_eq!(short.step_fuel, long.step_fuel[..8]);
        assert_eq!(long.step_fuel, immediate.step_fuel);
        assert_eq!(long.setup, immediate.setup);
        assert_eq!(long.pending.heap, immediate.pending.heap);
        assert_eq!(long.pending.execution, immediate.pending.execution);
        assert_eq!(long.settled, immediate.settled);
        assert_eq!(long.settlement, immediate.settlement);
    }
}

fn verify_bounded_history_inventory(path: &Path, store: &SqliteStore, head: &Head) {
    let independent = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut expected = Vec::new();
    for sql in [
        "SELECT space, key, value FROM pigiron_record ORDER BY space, key",
        "SELECT space, key, value FROM pigiron_collection ORDER BY space, key",
    ] {
        let mut statement = independent.prepare(sql).unwrap();
        expected.extend(
            statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, u8>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                    ))
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap(),
        );
    }
    let reopened = SqliteStore::open(path).unwrap();
    let budget = InventoryBudget {
        record_operations: 4,
        logical_bytes: 128 * 1024,
    };
    let mut cursor = None;
    let mut compared = 0;
    let mut exhausted = false;
    // Each point advances once, and each of the six namespaces/ranges ends once.
    for _ in 0..expected.len() + 6 {
        let reader = if compared < expected.len() / 2 {
            store
        } else {
            &reopened
        };
        let reply = reader.inventory_next(head, cursor.as_ref(), budget);
        assert_eq!(reply.work.record_operations, budget.record_operations);
        assert!(reply.work.logical_bytes <= budget.logical_bytes);
        assert!(reply.work.vm_steps < 200);
        assert_eq!(reply.work.fullscan_steps, 0);
        assert_eq!(reply.work.sorts, 0);
        assert_eq!(reply.work.autoindex_rows, 0);
        match reply.progress.unwrap() {
            InventoryProgress::Point {
                cursor: next,
                value,
            } => {
                let key = next.key().unwrap();
                let (space, expected_key, expected_value) = &expected[compared];
                assert_eq!(key.space as u8, *space);
                assert_eq!(&key.key, expected_key);
                assert_eq!(&value, expected_value);
                compared += 1;
                cursor = Some(next);
            }
            InventoryProgress::RangeBoundary(next) => cursor = Some(next),
            InventoryProgress::Exhausted => {
                exhausted = true;
                break;
            }
            InventoryProgress::Deferred => panic!("history point did not fit its grant"),
        }
    }
    assert!(exhausted);
    assert_eq!(compared, expected.len());
}

#[test]
fn native_history_inventory_distinguishes_cycles_and_active_roots() {
    for count in [8, 16] {
        let scratch = Scratch::new();
        let path = scratch.db();
        let store = SqliteStore::open(&path).unwrap();
        let setup = seed(&store, true);
        let mut group = store.begin(Some(&setup.revision)).unwrap();
        for _ in 0..count {
            run(&mut group, STEP);
        }
        let pending = publish(&store, group, "pending", &[setup.revision]);
        verify_bounded_history_inventory(&path, &store, &pending);
        // Find witnesses independently of the classifier. Read their bytes
        // through the revision-checked native adapter on each observation.
        let connection =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let keys = |space, sql| {
            let mut statement = connection.prepare(sql).unwrap();
            statement
                .query_map([space as u8], |row| {
                    Ok(PointKey {
                        space,
                        key: row.get(0)?,
                    })
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let cycles = keys(
            Space::Heap,
            "SELECT key FROM pigiron_record
            WHERE space = ?1 AND substr(key, 1, 1) = x'02'
            AND substr(key, 10) = x'006300790063006c0065'",
        );
        let roots = keys(
            Space::Root,
            "SELECT key FROM pigiron_record
            WHERE space = ?1 AND substr(key, 1, 13) = CAST('script-async/' AS BLOB)",
        );
        assert_eq!(cycles.len(), count);
        assert_eq!(roots.len(), count);

        let read = |head: &Head, keys: &[PointKey]| {
            let before = store.work();
            let records = store.read(head, keys).unwrap();
            let after = store.work();
            let points = keys.iter().zip(&records);
            let head_bytes = head.format_version.len()
                + head.revision.len()
                + head.frontier.len()
                + head.consumer.len();
            let point_bytes = points
                .clone()
                .map(|(key, value)| 1 + key.key.len() + value.as_ref().map_or(0, Vec::len))
                .sum::<usize>();
            assert_eq!(
                after.read_bytes - before.read_bytes,
                (head_bytes + point_bytes) as u64
            );
            assert_eq!(
                after.read_records - before.read_records,
                1 + records.iter().filter(|value| value.is_some()).count() as u64
            );
            records
        };

        let mut headers = Vec::new();
        for (key, value) in cycles.iter().zip(read(&pending, &cycles)) {
            let PointRole::StringProperty { owner, edges } =
                classify_point(&pending.format_version, key, &value.unwrap()).unwrap()
            else {
                panic!("expected cycle descriptor role");
            };
            assert_eq!(edges, [PointEdge::Object(owner)]);
            let mut header_key = vec![1];
            header_key.extend(owner.to_bytes());
            headers.push((
                owner,
                PointKey {
                    space: Space::Heap,
                    key: header_key,
                },
            ));
        }
        let header_keys = headers
            .iter()
            .map(|(_, key)| key.clone())
            .collect::<Vec<_>>();
        for ((owner, key), value) in headers.into_iter().zip(read(&pending, &header_keys)) {
            assert_eq!(
                classify_point(&pending.format_version, &key, &value.unwrap()).unwrap(),
                PointRole::OrdinaryObject(owner),
            );
        }

        let frames = roots
            .iter()
            .zip(read(&pending, &roots))
            .map(|(key, value)| {
                let PointRole::ActiveAsyncRoot(PointEdge::AsyncFrame(frame)) =
                    classify_point(&pending.format_version, key, &value.unwrap()).unwrap()
                else {
                    panic!("expected async root role");
                };
                frame
            })
            .collect::<Vec<_>>();
        for (frame, value) in frames.iter().zip(read(&pending, &frames)) {
            let PointRole::AsyncFrameHeader(edges) =
                classify_point(&pending.format_version, frame, &value.unwrap()).unwrap()
            else {
                panic!("expected async frame header");
            };
            let [PointEdge::Artifact(artifact), PointEdge::Object(_), PointEdge::Compartment(home), PointEdge::Object(_), PointEdge::Capability(_), PointEdge::Promise(awaited), PointEdge::PendingReaction { promise, .. }] =
                edges.as_slice()
            else {
                panic!("expected typed async frame edges");
            };
            assert_eq!(home.0, 1);
            assert_eq!(awaited, promise);
            let code = PointKey {
                space: Space::Code,
                key: artifact.to_vec(),
            };
            assert!(read(&pending, &[code])[0].is_some());
            let mut receiver = b"script-async-value/".to_vec();
            receiver.extend_from_slice(frame.key.strip_prefix(b"script-async-frame/").unwrap());
            receiver.extend_from_slice(&0_u32.to_be_bytes());
            let receiver = PointKey {
                space: Space::Execution,
                key: receiver,
            };
            let bytes = read(&pending, std::slice::from_ref(&receiver))
                .pop()
                .unwrap()
                .unwrap();
            assert_eq!(
                classify_point(&pending.format_version, &receiver, &bytes).unwrap(),
                PointRole::Unclassified,
            );
        }

        settle(&store, &pending);
        let settled = store.snapshot().unwrap().unwrap();
        verify_bounded_history_inventory(&path, &store, &settled);
        assert!(read(&settled, &roots).iter().all(Option::is_none));
        assert!(read(&settled, &frames).iter().all(Option::is_none));
        assert!(read(&settled, &cycles).iter().all(Option::is_some));
        assert_eq!(
            store.read(&pending, &roots).unwrap_err().kind,
            pigiron::store::StoreErrorKind::Stale,
        );
    }
}

#[test]
fn native_reachability_walk_follows_ordinary_owners_and_registration() {
    use pigiron::sqlite::classify_reachability;
    use pigiron::vm::admit_guest_compartment;

    const SOURCE: &str = r#"
        let keep = (function () {
            let captured = { capturedWitness: 1 };
            let receiver = { receiverWitness: 1 };
            let method = {
                methodHomeWitness: 1,
                getValue() { return captured; }
            }.getValue;
            return method.bind(receiver, { argumentWitness: 1 });
        })();
        let properties = Object.create({ prototypeWitness: 1 });
        properties[Symbol.iterator] = { symbolWitness: 1 };
        properties[Symbol.species] = { speciesWitness: 1 };
        (function () {
            let value = { accessorWitness: 1 };
            Object.defineProperty(properties, "accessor", { get() { return value; } });
        })();
        let arrow = (function () { return () => this; }).call({ arrowWitness: 1 });
        async function waitOn(value) { await value; }
        (function () {
            let unrooted = new Promise(function () {});
            unrooted.awaitedOnly = { awaitedWitness: 1 };
            waitOn(unrooted);
        })();
        let gate = new Promise(function () {});
        (function () {
            let parked = { parkedWitness: 1 };
            async function park() {
                await gate;
                return parked;
            }
            park();
        })();
        (function () {
            async function keepFrameValues() {
                let onlyHere = { scopeSlotWitness: 1 };
                ({ savedCompletionSlotWitness: 1 });
                {
                    ({ completionSlotWitness: 1 });
                    ({ operandSlotWitness: 1 })[await gate];
                    return onlyHere;
                }
            }
            keepFrameValues.call({ frameReceiverWitness: 1 });
        })();
        let view = new Uint8Array(4);
        globalThis.child = new Compartment({ guestValue: { guestWitness: 1 } });
        (function () {
            let a = { detachedWitness: 1 };
            let b = { otherDetachedWitness: 1 };
            let detachedPromise = new Promise(function () {});
            detachedPromise.invalidScopeWitness = 1;
            a.peer = b;
            b.peer = a;
        })();
    "#;
    const DROP_GUEST: &str = "delete globalThis.child;";
    const GUEST: &str = "guestWitness;";
    const PREPROVISION: &str = "42;";
    let scratch = Scratch::new();
    let store = SqliteStore::open(scratch.db()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();

    let compile =
        |source| compile_artifact_for_profile(source, ScriptProfile::ObjectMethods).unwrap();
    for source in [SOURCE, DROP_GUEST] {
        install_for_profile(
            &mut group,
            1,
            &compile(source),
            ScriptProfile::ObjectMethods,
        )
        .unwrap();
    }
    let preprovision = compile(PREPROVISION);
    install_for_profile(&mut group, 200, &preprovision, ScriptProfile::ObjectMethods).unwrap();
    run(&mut group, SOURCE);
    let guest = compile(GUEST);
    admit_guest_compartment(&mut group, 1, "child", &guest).unwrap();
    run(&mut group, DROP_GUEST);
    let head = publish(&store, group, "reachability", &[]);
    let reader = SqliteStore::open(scratch.db()).unwrap();

    let mut points = Vec::new();
    let mut cursor = None;
    loop {
        let reply = reader.inventory_next(
            &head,
            cursor.as_ref(),
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 128 * 1024,
            },
        );
        match reply.progress.unwrap() {
            InventoryProgress::Point {
                cursor: next,
                value,
            } => {
                points.push((next.key().unwrap().clone(), value));
                cursor = Some(next);
            }
            InventoryProgress::RangeBoundary(next) => cursor = Some(next),
            InventoryProgress::Exhausted => break,
            InventoryProgress::Deferred => panic!("ordinary inventory exhausted its grant"),
        }
    }
    assert!(!points.is_empty());
    let scanned = reader.work();
    let result = classify_reachability(
        &head.format_version,
        points.iter().map(|(key, value)| (key, value.as_slice())),
    )
    .unwrap();
    assert_eq!(reader.work(), scanned);

    let witness = |name: &str| {
        let name_bytes = name
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        &points
            .iter()
            .find(|(key, _)| {
                key.space == Space::Heap
                    && key.key.first() == Some(&2)
                    && key.key[9..] == name_bytes
            })
            .unwrap()
            .0
    };
    let frame_witnesses = [
        "scopeSlotWitness",
        "operandSlotWitness",
        "frameReceiverWitness",
        "completionSlotWitness",
        "savedCompletionSlotWitness",
    ];
    for (name, live) in [
        ("capturedWitness", true),
        ("receiverWitness", true),
        ("methodHomeWitness", true),
        ("argumentWitness", true),
        ("guestWitness", true),
        ("prototypeWitness", true),
        ("symbolWitness", true),
        ("speciesWitness", true),
        ("accessorWitness", true),
        ("arrowWitness", true),
        ("parkedWitness", true),
        ("awaitedWitness", true),
        ("detachedWitness", false),
        ("otherDetachedWitness", false),
        ("invalidScopeWitness", false),
    ]
    .into_iter()
    .chain(frame_witnesses.map(|name| (name, true)))
    {
        let key = witness(name);
        assert_eq!(result.reached.contains(&key), live, "{name}");
        assert!(!result.unresolved.contains(&key), "{name}");
    }

    // Find the receiver slot by its recorded heap object identity.
    let receiver = [&[6], &witness("frameReceiverWitness").key[1..9]].concat();
    let receiver_slot = points
        .iter()
        .find_map(|(key, bytes)| {
            let suffix = key.key.strip_prefix(b"script-async-value/")?;
            (suffix[8..] == 0_u32.to_be_bytes() && bytes == &receiver)
                .then_some((key, &suffix[..8]))
        })
        .unwrap();
    assert!(result.reached.contains(&receiver_slot.0));
    assert!(!result.unresolved.contains(&receiver_slot.0));
    let frame_root = [b"script-async/".as_slice(), receiver_slot.1].concat();
    let without_root = classify_reachability(
        &head.format_version,
        points
            .iter()
            .filter(|(key, _)| key.space != Space::Root || key.key != frame_root)
            .map(|(key, bytes)| (key, bytes.as_slice())),
    )
    .unwrap();
    assert!(!without_root.reached.contains(&receiver_slot.0));
    for name in frame_witnesses {
        assert!(!without_root.reached.contains(&witness(name)), "{name}");
    }

    let frame_header = [b"script-async-frame/".as_slice(), receiver_slot.1].concat();
    let scope_prefix = [b"script-async-scope/".as_slice(), receiver_slot.1].concat();
    let (scope_slot, _) = points
        .iter()
        .find(|(key, bytes)| {
            key.space == Space::Execution && key.key.starts_with(&scope_prefix) && bytes.len() == 9
        })
        .unwrap();
    let without_header = classify_reachability(
        &head.format_version,
        points
            .iter()
            .filter(|(key, _)| key.space != Space::Execution || key.key != frame_header)
            .map(|(key, bytes)| (key, bytes.as_slice())),
    )
    .unwrap();
    for key in [scope_slot, receiver_slot.0] {
        assert!(without_header.unresolved.contains(&key));
        assert!(!without_header.reached.contains(&key));
    }
    for name in frame_witnesses {
        assert!(!without_header.reached.contains(&witness(name)), "{name}");
    }

    // A scope slot cannot retain a Promise even when its object header exists.
    let promise_property = witness("invalidScopeWitness");
    let wrong_scope = [&[1], &promise_property.key[1..9]].concat();
    let wrong_scope_result = classify_reachability(
        &head.format_version,
        points.iter().map(|(key, bytes)| {
            if key == scope_slot {
                (key, wrong_scope.as_slice())
            } else {
                (key, bytes.as_slice())
            }
        }),
    )
    .unwrap();
    assert!(wrong_scope_result.reached.contains(&scope_slot));
    assert!(wrong_scope_result.unresolved.contains(&scope_slot));
    assert!(!wrong_scope_result.reached.contains(&promise_property));

    // A valid local encoding can still disagree with the owner's slot layout.
    let operand = [&[6], &witness("operandSlotWitness").key[1..9]].concat();
    let value_prefix = [b"script-async-value/".as_slice(), receiver_slot.1].concat();
    let (operand_slot, _) = points
        .iter()
        .find(|(key, bytes)| key.key.starts_with(&value_prefix) && bytes == &operand)
        .unwrap();
    let optional = [&[1], operand.as_slice()].concat();
    let extra = PointKey {
        space: Space::Execution,
        key: [value_prefix.as_slice(), &1025_u32.to_be_bytes()].concat(),
    };
    let invalid_slots = classify_reachability(
        &head.format_version,
        points
            .iter()
            .map(|(key, bytes)| {
                if key == operand_slot {
                    (key, optional.as_slice())
                } else {
                    (key, bytes.as_slice())
                }
            })
            .chain([(&extra, operand.as_slice())]),
    )
    .unwrap();
    for key in [operand_slot, &extra] {
        assert!(invalid_slots.unresolved.contains(&key));
        assert!(!invalid_slots.reached.contains(&key));
    }
    assert!(!invalid_slots
        .reached
        .contains(&witness("operandSlotWitness")));

    for artifact in [guest, preprovision] {
        assert!(result
            .reached
            .iter()
            .any(|key| key.space == Space::Code && key.key == artifact.identity()));
    }
    for (prefix, space) in [
        (b"script-guest/".as_slice(), Space::Root),
        (b"admit-guest:".as_slice(), Space::Execution),
        (b"script-endowment-home/".as_slice(), Space::Execution),
    ] {
        assert!(result
            .reached
            .iter()
            .any(|key| key.space == space && key.key.starts_with(prefix)));
    }
    // The parked frame retains its callee, whose closure reaches parkedWitness.
    let frames: Vec<_> = points
        .iter()
        .map(|(key, _)| key)
        .filter(|key| key.space == Space::Execution && key.key.starts_with(b"script-async-frame/"))
        .collect();
    assert!(!frames.is_empty());
    for frame in frames {
        assert!(result.reached.contains(&frame));
        assert!(!result.unresolved.contains(&frame));
    }
    let (buffer, _) = points
        .iter()
        .find(|(key, bytes)| {
            key.space == Space::Heap && key.key.first() == Some(&1) && bytes.first() == Some(&6)
        })
        .unwrap();
    assert!(result.reached.contains(&buffer));
    assert_eq!(reader.snapshot().unwrap().unwrap(), head);
}
