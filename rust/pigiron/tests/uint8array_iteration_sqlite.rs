#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, Head, NextHead, Output, PointKey, Publication, Space, StoreError, StoreErrorKind,
        StoreGroup, UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        compartment_global, create_uint8array_iteration_compartment,
        initialize_consumer_for_profile, open_consumer, run_delivery, DeliveryProgress, Endowment,
        Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::Uint8ArrayIteration;
const FORMAT: &str = UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT;
const SCHEDULE: &str = "pigiron-script-work-31";
const LIMIT: u64 = 1_000_000;
const OUT: u32 = 31;
const LINEAGE: [u8; 32] = [31; 32];
const CREATE: &str = "probe = savedProvider.call(view);";
const NEXT: &str = "savedNext.call(probe);";
const SUSPEND: &str = r#"
    var keys = view.keys(), values = view.values(), entries = view.entries();
    var marker = 31;
    function* walk() {
        check(marker === 31 && this === undefined);
        const firstKey = savedNext.call(keys);
        const firstValue = savedNext.call(values);
        const firstEntry = savedNext.call(entries);
        check(firstKey.value === 0 && firstValue.value === 5);
        check(firstEntry.value[0] === 0 && firstEntry.value[1] === 5);
        emit(11);
        yield 8;
        check(marker === 31 && this === undefined);
        const nextKey = savedNext.call(keys);
        const nextValue = savedNext.call(values);
        const nextEntry = savedNext.call(entries);
        check(nextKey.value === 1 && nextValue.value === 7);
        check(nextEntry.value[0] === 1 && nextEntry.value[1] === 7);
        check(firstEntry.value !== nextEntry.value && firstValue !== nextValue);
        check(firstEntry.value[1] === 5 && firstValue.value === 5 && alias[0] === 0);
        emit(21);
        for (const it of [values, keys, entries]) {
            const a = savedNext.call(it), b = savedNext.call(it);
            check(a !== b && a.done && b.done && a.value === undefined && b.value === undefined);
        }
        emit(22);
    }
    var generator = walk();
    const suspended = generator.next();
    check(!suspended.done && suspended.value === 8);
    view = undefined;
    emit(12);
"#;
const RESUME: &str = r#"
    alias[1] = 7;
    alias[0] = 0;
    emit(20);
    const done = generator.next();
    check(done.done && done.value === undefined);
    emit(23);
"#;

fn source(length: u32, unrelated: u32, method: &str) -> String {
    format!(
        r#"
        var buffer = new ArrayBuffer({length});
        var view = new Uint8Array(buffer, 4095, 2);
        var alias = new Uint8Array(buffer, 4095, 3);
        alias[0] = 5;
        var savedNext = [].values().next, probe, savedProvider = view[{method:?}];
        function check(ok) {{ if (!ok) throw 101; }}
        function emit(byte) {{ out(new Uint8Array([byte])); }}
        var unrelated = [];
        for (let i = 0; i < {unrelated}; i += 1) {{
            const view = new Uint8Array(new ArrayBuffer(8192));
            view[4096] = 15;
            unrelated.push([view, view.keys(), view.values(), view.entries(), {{}}]);
        }}
        "#
    )
}

fn head(store: &SqliteStore) -> Head {
    store.snapshot().unwrap().unwrap()
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn complete(group: &mut impl StoreGroup, script: &str, budget: u64) -> u64 {
    match run_delivery(group, 1, script, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, SCHEDULE);
            fuel.consumed
        }
        progress => panic!("{script}: {progress:?}"),
    }
}

fn setup(store: &SqliteStore, length: u32, unrelated: u32, method: &str) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, Lineage::new(LINEAGE), PROFILE).unwrap();
    create_uint8array_iteration_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: OUT,
        }],
    )
    .unwrap();
    let setup = source(length, unrelated, method);
    for script in [setup.as_str(), SUSPEND, RESUME, CREATE, NEXT] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    complete(&mut group, &setup, LIMIT);
    publish(group, "setup");
}

fn batch(store: &SqliteStore, revision: &str, expected: &[u8]) {
    let records = store.batch(&head(store), revision).unwrap().unwrap();
    assert_eq!(records.len(), expected.len());
    for (index, (record, byte)) in records.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, index as u64);
        assert_eq!(record.tag, OUT);
        assert_eq!(record.payload, [*byte]);
    }
}

type Point = (u8, Vec<u8>, Vec<u8>);

fn points(path: &Path) -> Vec<Point> {
    let db = rusqlite::Connection::open(path).unwrap();
    let mut query = db
        .prepare(
            "SELECT space, key, value FROM pigiron_record
         UNION ALL SELECT 1, key, value FROM pigiron_collection
         UNION ALL SELECT 5, key, value FROM pigiron_set_mask_pack ORDER BY 1, 2",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn open(store: &SqliteStore) -> impl StoreGroup + '_ {
    open_consumer(store, &head(store), Lineage::new(LINEAGE)).unwrap()
}

fn object(group: &mut impl StoreGroup, name: &str) -> ObjectId {
    let global = compartment_global(group, 1).unwrap().unwrap();
    let value = Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let Value::Object(id) = value else {
        panic!("{name}: {value:?}");
    };
    id
}

fn point(tag: u8, id: ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: cold::heap_key(tag, id, suffix),
    }
}

fn active_cursor(index: u64, view: ObjectId) -> Vec<u8> {
    [&[1][..], &index.to_be_bytes(), &[6], &view.to_bytes()].concat()
}

fn suspend(store: &SqliteStore) {
    let mut group = open(store);
    let view = object(&mut group, "view");
    complete(&mut group, SUSPEND, LIMIT);
    for (kind, name) in ["keys", "values", "entries"].into_iter().enumerate() {
        let id = object(&mut group, name);
        assert_eq!(
            group
                .read(&[point(1, id, &[]), point(17, id, &[])])
                .unwrap(),
            [Some(vec![10, kind as u8]), Some(active_cursor(1, view))]
        );
    }
    let buffer = object(&mut group, "buffer");
    let old = point(5, buffer, &0_u32.to_be_bytes());
    let upcoming = point(5, buffer, &1_u32.to_be_bytes());
    let pages = group.read(&[old, upcoming]).unwrap();
    assert_eq!(pages[0].as_ref().unwrap()[4095], 5);
    assert_eq!(pages[1], None);
    publish(group, "suspended");
    batch(store, "suspended", &[11, 12]);
}

fn resume(store: &SqliteStore, exact: Option<u64>) -> u64 {
    let mut group = open(store);
    let fuel = complete(&mut group, RESUME, exact.unwrap_or(LIMIT));
    assert_eq!(fuel, exact.unwrap_or(fuel));
    for name in ["keys", "values", "entries"] {
        let id = object(&mut group, name);
        assert_eq!(group.read(&[point(17, id, &[])]).unwrap(), [Some(vec![0])]);
    }
    let buffer = object(&mut group, "buffer");
    let old = point(5, buffer, &0_u32.to_be_bytes());
    let upcoming = point(5, buffer, &1_u32.to_be_bytes());
    let pages = group.read(&[old, upcoming]).unwrap();
    assert_eq!(pages[0], None);
    assert_eq!(pages[1].as_ref().unwrap()[0], 7);
    publish(group, "resumed");
    batch(store, "resumed", &[20, 21, 22, 23]);
    fuel
}

fn one_short(store: &SqliteStore, script: &str, exact: u64) {
    let mut group = open(store);
    assert!(matches!(
        run_delivery(&mut group, 1, script, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.schedule == SCHEDULE && fuel.consumed < exact
    ));
    group.discard().unwrap();
}

fn failed_resume(store: &SqliteStore, exact: u64) {
    let mut group = open(store);
    let result = run_delivery(&mut group, 1, RESUME, exact);
    let error = match result {
        Err(error) => error,
        Ok(DeliveryProgress::Quiescent { .. }) => match group.commit(
            NextHead {
                revision: "resumed".into(),
                format_version: FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ) {
            Publication::Failed(error) => error,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert!(
        error.to_string().contains("injected cursor failure"),
        "{error}"
    );
}

#[test]
#[ignore = "fresh SQLite process entry"]
fn sqlite_child() {
    let path = env::var_os("PIGIRON_UINT8_SQLITE_PATH").unwrap();
    let step = env::var("PIGIRON_UINT8_SQLITE_STEP").unwrap();
    let exact = env::var("PIGIRON_UINT8_SQLITE_FUEL").unwrap().parse().ok();
    let store = SqliteStore::open(path).unwrap();
    match step.as_str() {
        "setup" => setup(&store, 4098, 0, "entries"),
        "suspend" => suspend(&store),
        "short" => one_short(&store, RESUME, exact.unwrap()),
        "failed" => failed_resume(&store, exact.unwrap()),
        "corrupt" => {
            let mut group = open(&store);
            let error = run_delivery(&mut group, 1, NEXT, LIMIT).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
        }
        "resume" => assert_eq!(resume(&store, exact), exact.unwrap()),
        other => panic!("{other}"),
    }
}

fn child(path: &Path, step: &str, exact: Option<u64>) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "sqlite_child", "--ignored", "--nocapture"])
        .env("PIGIRON_UINT8_SQLITE_PATH", path)
        .env("PIGIRON_UINT8_SQLITE_STEP", step)
        .env(
            "PIGIRON_UINT8_SQLITE_FUEL",
            exact.map(|n| n.to_string()).unwrap_or_default(),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{step}:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn suspended_cursors_observe_alias_mutations_after_process_restart() {
    let control = cold::Fixture::new();
    let warm = SqliteStore::open(control.path()).unwrap();
    setup(&warm, 4098, 0, "entries");
    suspend(&warm);
    let exact = resume(&warm, None);

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    child(&path, "setup", None);
    child(&path, "suspend", None);
    let store = SqliteStore::open(&path).unwrap();
    let before = head(&store);
    let original = points(&path);
    let unchanged = || {
        assert_eq!(head(&store), before);
        assert_eq!(points(&path), original);
        assert!(store.batch(&before, "resumed").unwrap().is_none());
        batch(&store, "suspended", &[11, 12]);
    };
    child(&path, "short", Some(exact));
    unchanged();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_cursor BEFORE INSERT ON pigiron_record
         WHEN NEW.space = 1 AND substr(NEW.key, 1, 1) = X'11'
         BEGIN SELECT RAISE(ABORT, 'injected cursor failure'); END",
    )
    .unwrap();
    child(&path, "failed", Some(exact));
    unchanged();
    db.execute_batch("DROP TRIGGER reject_cursor").unwrap();
    drop(db);
    child(&path, "resume", Some(exact));
    assert_eq!(head(&store), head(&warm));
    assert_eq!(points(&path), points(&control.path()));
    batch(&store, "resumed", &[20, 21, 22, 23]);
}

#[derive(Debug, PartialEq, Eq)]
struct Read {
    key: PointKey,
    bound: Option<usize>,
    bytes: Option<usize>,
}

struct Observed<G> {
    group: G,
    reads: Vec<Read>,
}

impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn checkpoint_format(&self) -> &str {
        self.group.checkpoint_format()
    }
    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        self.group.consumer_lineage()
    }
    fn fail_group(&mut self) {
        self.group.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.group.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.group.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.group.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let values = self.group.read(keys)?;
        self.reads
            .extend(keys.iter().zip(&values).map(|(key, value)| Read {
                key: key.clone(),
                bound: None,
                bytes: value.as_ref().map(Vec::len),
            }));
        Ok(values)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.group.read_bounded(key, bound)?;
        self.reads.push(Read {
            key: key.clone(),
            bound: Some(bound),
            bytes: value.as_ref().map(Vec::len),
        });
        Ok(value)
    }
    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        bound: usize,
    ) -> Result<Option<usize>, StoreError> {
        let bytes = self.group.read_artifact_len(key, bound)?;
        self.reads.push(Read {
            key: key.clone(),
            bound: Some(bound),
            bytes,
        });
        Ok(bytes)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.group.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.group.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.group.discard()
    }
    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.group.commit(next, retire)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Work {
    fuel: u64,
    logical_reads: usize,
    logical_bytes: usize,
    sqlite_reads: u64,
    sqlite_bytes: u64,
}

fn measure_steps(path: &Path, method: &str) -> Vec<Work> {
    let mut results = Vec::new();
    for (revision, script) in [
        ("create", CREATE),
        ("present", NEXT),
        ("missing", NEXT),
        ("exhaustion", NEXT),
        ("done", NEXT),
    ] {
        let store = SqliteStore::open(path).unwrap();
        let before = head(&store);
        let original = points(path);
        let mut group = open(&store);
        let view = object(&mut group, "view");
        let buffer = object(&mut group, "buffer");
        let iterator = (script == NEXT).then(|| object(&mut group, "probe"));
        let mut observed = Observed {
            group,
            reads: Vec::new(),
        };
        let start = store.work();
        let fuel = complete(&mut observed, script, LIMIT);
        let end = store.work();
        assert_eq!(start.fullscan_steps, end.fullscan_steps, "{revision}");
        let mut expected = Vec::new();
        let mut reads = |key, bound, bytes| {
            expected.push(Read {
                key,
                bound: Some(bound),
                bytes,
            })
        };
        if let Some(iterator) = iterator {
            reads(point(1, iterator, &[]), 25, Some(2));
            reads(
                point(17, iterator, &[]),
                139,
                Some(if revision == "done" { 1 } else { 18 }),
            );
        }
        if revision != "done" {
            reads(point(1, view, &[]), 25, Some(17));
            reads(point(1, buffer, &[]), 25, Some(5));
        }
        if method != "keys" && matches!(revision, "present" | "missing") {
            let missing = revision == "missing";
            reads(
                point(5, buffer, &u32::from(missing).to_be_bytes()),
                4096,
                (!missing).then_some(4096),
            );
        }
        let actual: Vec<_> = observed
            .reads
            .iter()
            .filter(|read| {
                read.key.space == Space::Heap
                    && (matches!(read.key.key.first(), Some(5 | 17))
                        || read.key == point(1, view, &[])
                        || read.key == point(1, buffer, &[])
                        || iterator.is_some_and(|id| read.key == point(1, id, &[])))
            })
            .collect();
        assert_eq!(
            actual,
            expected.iter().collect::<Vec<_>>(),
            "{method} {revision}"
        );

        results.push(Work {
            fuel,
            logical_reads: observed.reads.len(),
            logical_bytes: observed.reads.iter().filter_map(|read| read.bytes).sum(),
            sqlite_reads: end.read_records - start.read_records,
            sqlite_bytes: end.read_bytes - start.read_bytes,
        });
        observed.discard().unwrap();
        let mut group = open(&store);
        for budget in 0..fuel {
            assert!(
                matches!(
                    run_delivery(&mut group, 1, script, budget).unwrap(),
                    DeliveryProgress::FuelExhausted { .. }
                ),
                "{method} {revision} with budget {budget} of {fuel}"
            );
        }
        group.discard().unwrap();
        assert_eq!(head(&store), before);
        assert_eq!(points(path), original);
        assert!(store.batch(&before, revision).unwrap().is_none());
        let mut group = open(&store);
        assert_eq!(complete(&mut group, script, fuel), fuel);
        publish(group, revision);
    }
    results
}

#[test]
fn typed_iterator_points_and_fuel_are_bounded_at_two_scales() {
    let mut fuel = Vec::new();
    for method in ["keys", "values", "entries"] {
        let short = cold::Fixture::new();
        setup(&SqliteStore::open(short.path()).unwrap(), 4098, 0, method);
        let large = cold::Fixture::new();
        setup(
            &SqliteStore::open(large.path()).unwrap(),
            65_536,
            128,
            method,
        );
        let short_work = measure_steps(&short.path(), method);
        assert_eq!(short_work, measure_steps(&large.path(), method), "{method}");
        fuel.push(short_work.iter().map(|work| work.fuel).collect::<Vec<_>>());
    }
    for (steps, increment) in fuel.iter().zip([5, 6, 9]) {
        assert_eq!(steps[1], steps[2]);
        let common = steps[4] - 4;
        assert_eq!(steps[3] - common, 5);
        assert_eq!(steps[1] - common, increment);
    }
}

#[test]
fn malformed_typed_iterator_points_fail_on_cold_use() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    setup(&store, 4098, 0, "values");
    let mut group = open(&store);
    complete(&mut group, CREATE, LIMIT);
    let iterator = object(&mut group, "probe");
    let view = object(&mut group, "view");
    let buffer = object(&mut group, "buffer");
    publish(group, "created");

    let before = head(&store);
    let original = points(&path);
    let cursor = point(17, iterator, &[]);
    let mut primitive_receiver = active_cursor(0, view);
    primitive_receiver.truncate(10);
    primitive_receiver[9] = 0; // The canonical undefined Value tag.
    let db = rusqlite::Connection::open(&path).unwrap();
    for (key, corrupt) in [
        (cursor.clone(), vec![1; 140]),
        (cursor, primitive_receiver),
        (point(1, iterator, &[]), vec![10, 3]),
        (point(1, buffer, &[]), vec![6, 0, 0, 0, 1]),
        (point(5, buffer, &0_u32.to_be_bytes()), vec![5; 4095]),
    ] {
        let previous = original
            .iter()
            .find(|(space, bytes, _)| *space == key.space as u8 && *bytes == key.key)
            .unwrap();
        let replace = |value: &[u8]| {
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value = ?1 WHERE space = ?2 AND key = ?3",
                    rusqlite::params![value, key.space as u8, key.key],
                )
                .unwrap(),
                1
            );
        };
        replace(&corrupt);
        let corrupt_points = points(&path);
        child(&path, "corrupt", None);
        assert_eq!(head(&store), before);
        assert_eq!(points(&path), corrupt_points);
        assert!(store.batch(&before, "retried").unwrap().is_none());
        replace(&previous.2);
        assert_eq!(points(&path), original);
    }

    let mut group = open(&store);
    complete(&mut group, NEXT, LIMIT);
    assert_eq!(
        group.read(&[point(17, iterator, &[])]).unwrap(),
        [Some(active_cursor(1, view))]
    );
    publish(group, "retried");
}
