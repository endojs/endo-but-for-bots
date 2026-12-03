//! Byte-level fixture and native cold-delivery witnesses for the BigInt profile.
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{collections::BTreeMap, env, path::Path, process::Command};

use pigiron::{
    heap::{Heap, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Change, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        compartment_global, create_bigint_primitive_compartment, evaluate, DeliveryProgress,
        Endowment, Evaluation, GuestError,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const FORMAT: &str = "46";
const SCHEDULE: &str = "pigiron-script-work-46";
const LIMIT: u64 = 100_000_000;
const TAG: u32 = 46;
const MAX_MAGNITUDE: usize = 131_071;
const SEED: &str = r#"
    globalThis.m = new Map();
    globalThis.target = new Map();
    globalThis.ordinary = new Map();
    ordinary.set(9n, 0x20_0000_0000_0001n);
    ordinary.set(9, "number");
    ordinary.set(0b1001n, -4n);
    globalThis.read = (function (saved) { return function () { return saved; }; })(ordinary.get(9n));
"#;
const DURABLE: &str = r#"
    (function () {
        if (ordinary.size !== 2 || ordinary.get(0o11n) !== -4n ||
            ordinary.get(9) !== "number" || read() !== -4n || ordinary.has(10n)) return false;
        let before = ordinary.keys();
        if (before.next().value !== 9n || before.next().value !== 9 || !before.next().done) return false;
        if (!ordinary.delete(0x9n)) return false;
        ordinary.set(9n, -4n);
        let after = ordinary.keys();
        return after.next().value === 9 && after.next().value === 9n && after.next().done;
    })();
"#;
const HIT: &str = "m.get(4n) === 4n;";
const MISS: &str = "m.get(5n) === undefined;";
const WIDE_GET: &str = "typeof m.get(4n) === 'bigint';";
const WIDE_INSERT: &str = r#"
    const wide = m.get(4n);
    target.set(wide, wide);
    target.get(wide) === wide && target.size === 1;
"#;
const UNSUPPORTED: &str = r#"
    try {
        m.set(4n, 5);
        out(new Uint8Array([1]));
        4n + 1n;
    } catch (e) {
        m.set(4n, 6);
    } finally {
        m.set(4n, 7);
    }
"#;
const STRESS: &str = r#"
    target.set(8n, 9n);
    out(new Uint8Array([46]));
    for (let i = 0; i < 65; i += 1) m.get(4n);
    true;
"#;
const WIDE_REOPEN: &str = "target.size === 1 && target.get(m.get(4n)) === m.get(4n);";
const CLEAN: &str = "target.size === 0 && typeof m.get(4n) === 'bigint';";
const STAGED: &str = "target.set(7n, 42n); out(new Uint8Array([42]));";
const STAGED_OK: &str = "target.size === 1 && target.get(7n) === 42n && !target.has(8n);";

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), FORMAT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn completed(group: &mut impl StoreGroup, source: &str, fuel: u64, expected: Value) -> u64 {
    match evaluate(group, 1, source, fuel).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, SCHEDULE);
            assert_eq!(value, expected, "{source}");
            fuel.consumed
        }
        other => panic!("evaluate {source} at {fuel}: {other:?}"),
    }
}

fn heap_point(tag: u8, object: ObjectId, suffix: &[u8]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &object.to_bytes(), suffix].concat(),
    }
}

fn entry_point(map: ObjectId, key: &[u8]) -> PointKey {
    heap_point(3, map, &[&[0; 8][..], key].concat())
}

fn wide_value(length: usize) -> Vec<u8> {
    let mut value = vec![0; length + 2];
    value[0] = 0x0d;
    value[2] = 0x80;
    *value.last_mut().unwrap() = 1;
    value
}

fn map_fixture(map: ObjectId, first_value: &[u8], unrelated: u16) -> Vec<Change> {
    let size = u64::from(unrelated) + 1;
    let size_bytes = size.to_be_bytes();
    let mut points = vec![Change::Put(
        heap_point(1, map, &[]),
        [&[2][..], &size_bytes, &size_bytes, &[0; 8]].concat(),
    )];
    let mut masks = BTreeMap::<(u8, u64), u16>::new();
    for ordinal in 0..size {
        let mut key = vec![0x0d, 0, 4];
        if ordinal != 0 {
            key.resize(4_097, 0);
            key[2] = 0x80;
            let counter = u16::try_from(ordinal - 1).unwrap().to_be_bytes();
            key[4_095..].copy_from_slice(&counter);
        }
        let value = if ordinal == 0 { first_value } else { &[0][..] };
        let ordinal_bytes = ordinal.to_be_bytes();
        points.push(Change::Put(
            entry_point(map, &key),
            [&ordinal_bytes[..], value].concat(),
        ));
        points.push(Change::Put(
            heap_point(4, map, &[&[0; 8][..], &ordinal_bytes].concat()),
            key,
        ));
        for depth in 0..16 {
            let prefix = if depth == 0 {
                0
            } else {
                ordinal >> (4 * (16 - depth))
            };
            let child = (ordinal >> (4 * (15 - depth))) & 0xf;
            *masks.entry((depth, prefix)).or_default() |= 1 << child;
        }
    }
    for ((depth, prefix), bits) in masks {
        points.push(Change::Put(
            heap_point(
                0x12,
                map,
                &[&[0; 8][..], &[depth], &prefix.to_be_bytes()].concat(),
            ),
            bits.to_be_bytes().to_vec(),
        ));
    }
    points
}

fn seed(path: &Path, first_value: &[u8], unrelated: u16) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_bigint_primitive_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [
        SEED,
        DURABLE,
        HIT,
        MISS,
        WIDE_GET,
        WIDE_INSERT,
        WIDE_REOPEN,
        UNSUPPORTED,
        STRESS,
        CLEAN,
        STAGED,
        STAGED_OK,
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        evaluate(&mut group, 1, SEED, LIMIT).unwrap(),
        (
            DeliveryProgress::Quiescent { .. },
            Some(Evaluation::Completed(_))
        )
    ));
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let Value::Object(map) = heap.get_property(global, &[u16::from(b'm')]).unwrap() else {
        panic!("fixture did not initialize a Map");
    };
    group
        .stage_group(&map_fixture(map, first_value, unrelated))
        .unwrap();
    publish(group, "parked");
}

fn replay(path: &Path, mode: &str, fuel: u64) {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let start = store.work();
    let consumed = match mode {
        "hit" => completed(&mut group, HIT, fuel, Value::Bool(true)),
        "miss" => completed(&mut group, MISS, fuel, Value::Bool(true)),
        "hit-short" | "miss-short" | "wide-short" => {
            let source = match mode {
                "hit-short" => HIT,
                "miss-short" => MISS,
                _ => WIDE_GET,
            };
            assert!(matches!(
                evaluate(&mut group, 1, source, fuel).unwrap(),
                (DeliveryProgress::FuelExhausted { .. }, None)
            ));
            0
        }
        "wide" => completed(&mut group, WIDE_GET, fuel, Value::Bool(true)),
        "wide-reopen" => completed(&mut group, WIDE_REOPEN, fuel, Value::Bool(true)),
        "durable" => completed(&mut group, DURABLE, fuel, Value::Bool(true)),
        "insert" => {
            let consumed = completed(&mut group, WIDE_INSERT, fuel, Value::Bool(true));
            publish(group, "inserted");
            println!("BIGINT46 {consumed} 0 0");
            return;
        }
        "corrupt" => {
            let error = evaluate(&mut group, 1, WIDE_GET, fuel).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error:?}");
            assert_eq!(store.snapshot().unwrap(), Some(head));
            return;
        }
        "unsupported" => {
            completed(&mut group, STAGED, LIMIT, Value::Undefined);
            assert!(matches!(
                evaluate(&mut group, 1, UNSUPPORTED, fuel).unwrap(),
                (
                    DeliveryProgress::Rejected,
                    Some(Evaluation::Abrupt(GuestError::Unsupported))
                )
            ));
            completed(&mut group, HIT, LIMIT, Value::Bool(true));
            completed(&mut group, STAGED_OK, LIMIT, Value::Bool(true));
            publish(group, "prior-work");
            let published = store.snapshot().unwrap().unwrap();
            let batch = store.batch(&published, "prior-work").unwrap().unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(
                (batch[0].tag, batch[0].ordinal, batch[0].payload.as_slice()),
                (TAG, 0, &[42][..])
            );
            return;
        }
        "short" => {
            assert!(matches!(
                evaluate(&mut group, 1, STRESS, fuel).unwrap(),
                (DeliveryProgress::FuelExhausted { .. }, None)
            ));
            completed(&mut group, CLEAN, LIMIT, Value::Bool(true));
            assert!(store.batch(&head, "replayed").unwrap().is_none());
            0
        }
        "calibrate" => completed(&mut group, STRESS, fuel, Value::Bool(true)),
        "retry" => {
            let consumed = completed(&mut group, STRESS, fuel, Value::Bool(true));
            assert_eq!(consumed, fuel);
            publish(group, "replayed");
            let published = store.snapshot().unwrap().unwrap();
            let batch = store.batch(&published, "replayed").unwrap().unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(
                (batch[0].tag, batch[0].ordinal, batch[0].payload.as_slice()),
                (TAG, 0, &[46][..])
            );
            println!("BIGINT46 {consumed} 0 0");
            return;
        }
        _ => panic!("unknown BigInt replay mode {mode}"),
    };
    let stop = store.work();
    assert_eq!(stop.fullscan_steps - start.fullscan_steps, 0);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(head));
    println!(
        "BIGINT46 {consumed} {} {}",
        stop.read_records - start.read_records,
        stop.read_bytes - start.read_bytes,
    );
}

#[test]
#[ignore = "fresh native process for profile 46 checkpoint replay"]
fn bigint46_child() {
    let path = env::var_os("PIGIRON_BIGINT46_DB").unwrap();
    let mode = env::var("PIGIRON_BIGINT46_STEP").unwrap();
    let fuel = env::var("PIGIRON_BIGINT46_FUEL").unwrap().parse().unwrap();
    replay(Path::new(&path), &mode, fuel);
}

fn child(path: &Path, mode: &str, fuel: u64) -> Option<[u64; 3]> {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "bigint46_child", "--ignored", "--nocapture"])
        .env("PIGIRON_BIGINT46_DB", path)
        .env("PIGIRON_BIGINT46_STEP", mode)
        .env("PIGIRON_BIGINT46_FUEL", fuel.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(
        result.status.success(),
        "fresh {mode} at {fuel}: {stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    stdout.lines().find_map(|line| {
        let data = line.strip_prefix("BIGINT46 ")?;
        let words: Vec<u64> = data
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        Some(words.try_into().unwrap())
    })
}

#[test]
fn cold_map_membership_is_independent_of_4096_wide_unrelated_keys() {
    let small = Fixture::new();
    let large = Fixture::new();
    for (fixture, unrelated) in [(&small, 0), (&large, 4_096)] {
        seed(&fixture.path(), &[0x0d, 0, 4], unrelated);
    }
    for mode in ["hit", "miss"] {
        let control = child(&small.path(), mode, LIMIT).unwrap();
        assert!(control[2] < 4_097);
        assert_eq!(
            child(&large.path(), mode, control[0]),
            Some(control),
            "{mode}"
        );
        let cutoff = format!("{mode}-short");
        assert_eq!(child(&large.path(), &cutoff, control[0] - 1).unwrap()[0], 0);
    }
    child(&small.path(), "durable", LIMIT).unwrap();
    assert_eq!(child(&small.path(), "unsupported", LIMIT), None);
}

#[test]
fn maximum_width_bigint_points_reopen_and_repeated_reads_retry_beyond_eight_mib() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let encoded = wide_value(MAX_MAGNITUDE);
    // 65 selected value bodies already exceed 8 MiB before any decode or execution cost.
    assert!(65 * (8 + encoded.len()) > 8_388_608);
    seed(&path, &encoded, 0);
    let [calibrated, _, _] = child(&path, "calibrate", LIMIT).unwrap();
    assert!(calibrated > 8_388_608);
    assert_eq!(child(&path, "short", calibrated - 1).unwrap()[0], 0);
    assert_eq!(child(&path, "retry", calibrated).unwrap()[0], calibrated);
    let wide_fixture = Fixture::new();
    let path = wide_fixture.path();
    seed(&path, &wide_value(MAX_MAGNITUDE), 0);
    let [wide_read, _, _] = child(&path, "wide", LIMIT).unwrap();
    assert!(wide_read >= 131_081 + 131_073);
    assert_eq!(child(&path, "wide-short", wide_read - 1).unwrap()[0], 0);
    assert_eq!(child(&path, "wide", wide_read).unwrap()[0], wide_read);
    let [insert, _, _] = child(&path, "insert", LIMIT).unwrap();
    assert!(insert >= 393_269);
    child(&path, "wide-reopen", LIMIT).unwrap();

    let store = SqliteStore::open(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let name: Vec<_> = "target".encode_utf16().collect();
    let mut heap = Heap::for_initialization(&mut group);
    let Value::Object(target) = heap.get_property(global, &name).unwrap() else {
        panic!("persisted target is not a Map");
    };
    group.discard().unwrap();
    let value = wide_value(MAX_MAGNITUDE);
    let entry = entry_point(target, &value);
    let order = heap_point(4, target, &[0; 16]);
    assert_eq!((entry.key.len(), order.key.len()), (131_090, 25));
    assert_eq!(
        store.read(&head, &[entry, order]).unwrap(),
        [Some([&[0; 8][..], &value].concat()), Some(value)],
    );
}

#[test]
fn cold_selected_bigint_rejects_noncanonical_and_oversized_values() {
    for value in [vec![0x0d, 0, 0, 4], wide_value(MAX_MAGNITUDE + 1)] {
        let fixture = Fixture::new();
        seed(&fixture.path(), &value, 0);
        assert_eq!(child(&fixture.path(), "corrupt", LIMIT), None);
    }
}

#[cfg(feature = "browser-cli")]
mod transfer {
    use super::*;
    use pigiron::{
        store::transfer::LogicalCheckpoint,
        vm::{initialize_consumer_for_profile, open_consumer, Lineage},
    };

    const LINEAGE: Lineage = Lineage::new([46; 32]);
    const LINEAGE_HEX: &str = "2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e";
    const EXTENSION_FORMAT: &str = "46+consumer-invoke-1";
    const PARK: &str = r#"
        var reply;
        let input = new Promise(resolve => { reply = resolve; });
        async function compare() {
            const equal = -0x80000001n === await input;
            out(new Uint8Array([equal ? 46 : 0]));
        }
        compare();
    "#;
    const RESOLVE: &str = "reply(-0x80000001n);";

    fn publish_extension(group: impl StoreGroup, revision: &str) {
        assert_eq!(group.checkpoint_format(), EXTENSION_FORMAT);
        let result = group.commit(
            NextHead {
                revision: revision.into(),
                format_version: EXTENSION_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        );
        assert!(matches!(result, Publication::Committed(_)), "{result:?}");
    }

    #[test]
    #[ignore = "fresh native process for a transferred profile 46 continuation"]
    fn bigint46_resume_child() {
        let path = env::var_os("PIGIRON_BIGINT46_DB").unwrap();
        let store = SqliteStore::open(path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let result = evaluate(&mut group, 1, RESOLVE, LIMIT).unwrap();
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(_))) = result else {
            panic!("resolving suspended BigInt comparison: {result:?}");
        };
        publish_extension(group, "resumed");
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, "resumed").unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(
            (batch[0].tag, batch[0].ordinal, batch[0].payload.as_slice()),
            (TAG, 0, &[46][..])
        );
        println!("BIGINT46_CONTINUATION {}", fuel.consumed);
    }

    fn resume(path: &Path) -> u64 {
        let result = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "transfer::bigint46_resume_child",
                "--ignored",
                "--nocapture",
            ])
            .env("PIGIRON_BIGINT46_DB", path)
            .output()
            .unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        stdout
            .lines()
            .find_map(|line| line.strip_prefix("BIGINT46_CONTINUATION "))
            .unwrap()
            .parse()
            .unwrap()
    }

    #[test]
    fn native_typed_transfer_preserves_bigint_in_suspended_operand() {
        let origin = Fixture::new();
        let source = SqliteStore::open(origin.path()).unwrap();
        let mut group = source.begin(None).unwrap();
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
        create_bigint_primitive_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: TAG,
            }],
        )
        .unwrap();
        for script in [PARK, RESOLVE] {
            let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
            install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
        }
        assert!(matches!(
            evaluate(&mut group, 1, PARK, LIMIT).unwrap(),
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(_))
            )
        ));
        publish_extension(group, "parked");

        let transfer = source.export_transfer(LINEAGE_HEX).unwrap().to_json();
        let imported = Fixture::new();
        let store = SqliteStore::open(imported.path()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&transfer, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
        assert_eq!(
            store.export_transfer(LINEAGE_HEX).unwrap().to_json(),
            transfer
        );
        drop(store);
        drop(source);

        assert_eq!(resume(&origin.path()), resume(&imported.path()));
    }
}
