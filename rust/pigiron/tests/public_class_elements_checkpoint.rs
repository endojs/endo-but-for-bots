//! Fresh-process replay of class elements and frozen profile 36 checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreErrorKind, StoreGroup, PUBLIC_CLASS_ELEMENTS_FORMAT},
    vm::{
        create_public_class_elements_compartment, open_consumer, recover_resolver, run_delivery,
        run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin, Scalar,
    },
};

#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;
#[path = "../src/artifact/sha256.rs"]
mod sha256;

const ALLOWANCE: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::PublicClassElements;
const LINEAGE: Lineage = Lineage::new([37; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const OLD_RESOLVE: &str = "out(new Uint8Array([42])); reply(29);";
const SEED: &str = r#"
    let settle, finishArrow, Escaped, instance;
    const gate = new Promise(resolve => { settle = resolve; });
    const arrowGate = new Promise(resolve => { finishArrow = resolve; });
    let converted = 0, generated = 0, started = 0, skipped = 0;
    const first = { toString() { converted++; return 'first'; } };
    const genKey = { toString() { generated++; return 'first'; } };
    const earlier = Symbol('earlier'), later = Symbol('later'), run = Symbol('run');
    class Parent { get value() { return this.n; } }

    async function build() {
        class Pending extends Parent {
            [first] = 11;
            static [earlier] = 12;
            [await gate] = () => super.value;
            static { Escaped = this; started++; throw 3; }
            static [later] = ++skipped;
            [run] = async () => {
                await arrowGate;
                return [super.value, new.target === undefined, this === instance];
            };
            n = 7;
        }
    }

    function* generatorBuild() {
        return class { [genKey] = 21; [yield 9] = 22; };
    }
    const waiting = generatorBuild();
    if (waiting.next().value !== 9) throw 18;
    build().catch(e => { out(new Uint8Array([e, converted, started, skipped])); });
"#;
const SETTLE: &str = r#"
    out(new Uint8Array([41]));
    settle(15);
    const G = waiting.next('second').value;
    const g = new G();
    out(new Uint8Array([g.first, g.second, generated]));
"#;
const CONSTRUCT: &str = r#"
    instance = new Escaped();
    out(new Uint8Array([
        instance.first, instance[15](), instance[15].name === '15',
        instance[run].name === '[run]', Escaped[earlier], !(later in Escaped), skipped
    ]));
    instance[run]().then(values => { out(new Uint8Array(values)); });
"#;
const WAKE: &str = r#"
    Object.setPrototypeOf(Escaped.prototype, { get value() { return this.n + 3; } });
    finishArrow();
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    if expected.is_empty() {
        assert_eq!(store.batch(&head, revision).unwrap(), None);
        return;
    }
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (ordinal, (record, payload)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.tag, 37);
        assert_eq!(&record.payload, payload);
    }
}

fn digest(bytes: &[u8]) -> String {
    sha256::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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

fn point_digest(points: &[Point]) -> String {
    let mut bytes = Vec::new();
    for (space, key, value) in points {
        bytes.push(*space);
        for field in [key, value] {
            bytes.extend((field.len() as u64).to_be_bytes());
            bytes.extend(field);
        }
    }
    digest(&bytes)
}

fn selected_points<'a>(points: &'a [Point], prefix: &[u8]) -> Vec<&'a Point> {
    points
        .iter()
        .filter(|(space, key, _)| *space == 3 && key.starts_with(prefix))
        .collect()
}

fn seed(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_public_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 37,
        }],
    )
    .unwrap();
    for source in [SEED, SETTLE, CONSTRUCT, WAKE] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let progress = run_delivery(&mut group, 1, SEED, ALLOWANCE).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    publish(group, "parked");
}

#[derive(Clone, Copy)]
enum Expected {
    Quiescent,
    Short,
    Corrupt,
}

fn replay(path: &Path, action: &str, budget: u64, expected: Expected) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let (from, to, outputs): (&str, &str, &[&[u8]]) = match action {
        "settle" => ("parked", "settled", &[&[41], &[21, 22, 1], &[3, 1, 1, 0]]),
        "construct" => ("settled", "constructed", &[&[11, 7, 1, 1, 12, 1, 0]]),
        "wake-arrow" => ("constructed", "awake", &[&[10, 1, 1]]),
        "old-bare" => ("parked", "settled", &[&[42], &[1, 6, 19, 1]]),
        "old-retained" => ("parked", "settled", &[&[1, 6, 19, 1]]),
        _ => panic!("unknown replay action {action}"),
    };
    let format = match action {
        "old-bare" => "36",
        "old-retained" => "36+consumer-invoke-1",
        _ => PUBLIC_CLASS_ELEMENTS_FORMAT,
    };
    assert_eq!(head.revision, from);
    assert_eq!(head.format_version, format);
    let (progress, group) = if action == "old-retained" {
        let pin = recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let progress = run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(29.0f64.to_bits()),
            budget,
        );
        (progress, group)
    } else {
        let source = match action {
            "settle" => SETTLE,
            "construct" => CONSTRUCT,
            "wake-arrow" => WAKE,
            "old-bare" => OLD_RESOLVE,
            _ => unreachable!(),
        };
        let mut group = store.begin(Some(from)).unwrap();
        let progress = run_delivery(&mut group, 1, source, budget);
        (progress, group)
    };

    match expected {
        Expected::Short => {
            let progress = progress.unwrap();
            assert!(
                matches!(progress, DeliveryProgress::FuelExhausted { .. }),
                "{progress:?}"
            );
        }
        Expected::Corrupt => {
            assert_eq!(progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        }
        Expected::Quiescent => {
            let DeliveryProgress::Quiescent { fuel } = progress.unwrap() else {
                panic!("replay failed in {action}");
            };
            assert_eq!(fuel.schedule, format!("pigiron-script-work-{format}"));
            if budget != ALLOWANCE {
                assert_eq!(fuel.consumed, budget);
            }
            assert_eq!(store.work().fullscan_steps, 0);
            publish(group, to);
            assert_batch(&store, to, outputs);
            return fuel.consumed;
        }
    }
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_batch(&store, to, &[]);
    0
}

#[test]
#[ignore = "fresh native SQLite process entry"]
fn checkpoint_child() {
    let path = env::var_os("PIGIRON_CLASS37_DB").unwrap();
    let action = env::var("PIGIRON_CLASS37_ACTION").unwrap();
    let budget = env::var("PIGIRON_CLASS37_BUDGET").unwrap().parse().unwrap();
    let expected = match env::var("PIGIRON_CLASS37_EXPECT").unwrap().as_str() {
        "exact" => Expected::Quiescent,
        "short" => Expected::Short,
        "corrupt" => Expected::Corrupt,
        _ => unreachable!(),
    };
    println!(
        "work {}",
        replay(Path::new(&path), &action, budget, expected)
    );
}

fn child(path: &Path, action: &str, budget: u64, expected: &str) -> u64 {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "checkpoint_child", "--ignored", "--nocapture"])
        .env("PIGIRON_CLASS37_DB", path)
        .env("PIGIRON_CLASS37_ACTION", action)
        .env("PIGIRON_CLASS37_BUDGET", budget.to_string())
        .env("PIGIRON_CLASS37_EXPECT", expected)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{action} with {expected}: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("work "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn cold_class_discovery_escaped_constructor_and_arrow_replay() {
    const FIELD_PREFIX: &[u8] = b"script-class-field-key/";
    const ARROW_PREFIX: &[u8] = b"script-class-element-arrow/";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path);
    let parked = points(&path);
    assert_eq!(selected_points(&parked, FIELD_PREFIX).len(), 3);

    let damaged = cold::Fixture::new();
    fs::copy(&path, damaged.path()).unwrap();
    let db = rusqlite::Connection::open(damaged.path()).unwrap();
    let (_, key, _) = selected_points(&parked, FIELD_PREFIX)[0];
    assert_eq!(
        db.execute("DELETE FROM pigiron_record WHERE space=3 AND key=?1", [key],)
            .unwrap(),
        1
    );
    drop(db);
    let before_error = points(&damaged.path());
    child(&damaged.path(), "settle", ALLOWANCE, "corrupt");
    assert_eq!(points(&damaged.path()), before_error);

    let control = cold::Fixture::new();
    let control_path = control.path();
    fs::copy(&path, &control_path).unwrap();
    for (action, keys, arrows) in [("settle", 5, 0), ("construct", 5, 2), ("wake-arrow", 5, 2)] {
        let before = points(&path);
        let work = replay(&control_path, action, ALLOWANCE, Expected::Quiescent);
        child(&path, action, work - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, action, work, "exact"), work);
        let after = points(&path);
        assert_eq!(after, points(&control_path));
        assert_eq!(selected_points(&after, FIELD_PREFIX).len(), keys);
        assert_eq!(selected_points(&after, ARROW_PREFIX).len(), arrows);
        println!("{action}: {work} fuel");
    }
}

#[test]
fn frozen_v36_checkpoints_replay_exactly_without_readmission() {
    for (action, bytes, file, parked, settled, work) in [
        (
            "old-bare",
            include_bytes!("support/public-class-elements/v36-bare.sqlite").as_slice(),
            "713eaf91fa6c4ef559a7dd41eca2af9a95bba5ffd5b6fe315566ec737f3f657d",
            "e03a13cf4c966c3b8d4a2e88bd9e2d386c63cd7276e578e8be8dbd5363bda975",
            "33315c49f19243ac4a917b4c2339ef532a5413d86ccda217c808e50b5ce17b9a",
            302,
        ),
        (
            "old-retained",
            include_bytes!("support/public-class-elements/v36-retained.sqlite").as_slice(),
            "a4a9b78432ee19dc3724a8040e5a821bc6849a030bfa1ebb0b223621f029da57",
            "492d185ff8b0cfac933c6a9493cf6215232670532484ae5fdad26db9d16183ba",
            "03ef402d905ec14f0806e77ff89866720078437631bb4d8925f7b685dd8b61af",
            1437,
        ),
    ] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        assert_eq!(digest(bytes), file);
        fs::write(&path, bytes).unwrap();
        let before = points(&path);
        assert_eq!(point_digest(&before), parked);
        child(&path, action, work - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, action, work, "exact"), work);
        assert_eq!(point_digest(&points(&path)), settled);
    }
}

const READ_FIELD: &str = "out(new Uint8Array([selectedObject.wanted]));";
const CONSTRUCT_FIELD: &str = "out(new Uint8Array([new Selected().wanted]));";
const FIELD_KEYS: &[u8] = b"script-class-field-key/";

fn seed_classes_at_scale(path: &Path, unrelated: u32) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_public_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 37,
        }],
    )
    .unwrap();
    let selected = "class Selected { ['wanted'] = 41; } const selectedObject = new Selected();";
    let many = format!("const retainedClasses = []; for (let i=0; i < {unrelated}; i++) {{ retainedClasses.push(class {{ ['other'] = i; }}); }}");
    for source in [selected, many.as_str(), READ_FIELD, CONSTRUCT_FIELD] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    for source in [selected, many.as_str()] {
        assert!(matches!(
            run_delivery(&mut group, 1, source, 1_000_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    publish(group, "populated");
}

#[test]
#[ignore = "fresh native SQLite field lookup process"]
fn measure_class_lookup_child() {
    let path = env::var_os("PIGIRON_CLASS37_SCALE_DB").unwrap();
    let construct = env::var_os("PIGIRON_CLASS37_CONSTRUCT").unwrap() == "yes";
    let source = if construct {
        CONSTRUCT_FIELD
    } else {
        READ_FIELD
    };
    let store = SqliteStore::open(path).unwrap();
    let mut group = cold::Observed::new(store.begin(Some("populated")).unwrap());
    let DeliveryProgress::Quiescent { fuel } =
        run_delivery(&mut group, 1, source, 1_000_000).unwrap()
    else {
        panic!("expected a quiescent field lookup")
    };
    let reads = group.trace.reads.len() as u64;
    let bytes = group
        .trace
        .reads
        .iter()
        .map(|(point, size)| (point.key.len() + size.unwrap_or(0)) as u64)
        .sum::<u64>();
    let keys = group
        .trace
        .reads
        .iter()
        .filter(|(key, _)| key.key.starts_with(FIELD_KEYS))
        .count();
    assert_eq!(keys, usize::from(construct));
    assert_eq!(group.trace.outputs, [41]);
    publish(group, "read");
    assert_batch(&store, "read", &[&[41]]);
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0);
    println!(
        "class lookup {} {reads} {bytes} {} {} {}",
        fuel.consumed, work.read_records, work.read_bytes, work.vm_steps
    );
}

#[test]
fn selected_field_work_is_independent_of_unrelated_classes() {
    let mut baseline = None;
    for count in [1, 256] {
        let fixture = cold::Fixture::new();
        seed_classes_at_scale(&fixture.path(), count);
        let mut results = Vec::new();
        for construct in [false, true] {
            let copy = cold::Fixture::new();
            fs::copy(fixture.path(), copy.path()).unwrap();
            let result = Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "measure_class_lookup_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PIGIRON_CLASS37_SCALE_DB", copy.path())
                .env(
                    "PIGIRON_CLASS37_CONSTRUCT",
                    if construct { "yes" } else { "no" },
                )
                .output()
                .unwrap();
            let text = String::from_utf8(result.stdout).unwrap();
            assert!(
                result.status.success(),
                "{text} {}",
                String::from_utf8_lossy(&result.stderr)
            );
            let line = text
                .lines()
                .find_map(|l| l.strip_prefix("class lookup "))
                .unwrap();
            let costs: Vec<u64> = line
                .split_whitespace()
                .map(|value| value.parse().unwrap())
                .collect();
            assert_eq!(costs.len(), 6);
            println!("profile 37 field work at {count} unrelated classes (construct={construct}): {costs:?}");
            results.push(costs);
        }
        if let Some(previous) = &baseline {
            assert_eq!(previous, &results);
        } else {
            baseline = Some(results);
        }
    }
}
