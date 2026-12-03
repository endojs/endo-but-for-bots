//! Fresh-process replay of optional chains, logical assignment and frozen profile 38 checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        NextHead, Publication, StoreErrorKind, StoreGroup,
        OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    },
    vm::{
        create_optional_chains_and_logical_assignment_compartment, open_consumer, recover_resolver,
        run_delivery, run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin, Scalar,
    },
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;
use checkpoint_points::{digest, point_digest, points};

const ALLOWANCE: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::OptionalChainsAndLogicalAssignment;
const LINEAGE: Lineage = Lineage::new([39; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const OLD_RESOLVE: &str = "out(new Uint8Array([42])); reply(29);";
const SEED: &str = r#"
    let settle, reject;
    const gate = new Promise((yes,no) => { settle = yes; reject = no; });
    const sym = Symbol('key');
    let conversions = 0, gets = 0;
    const key = { [Symbol.toPrimitive]() { conversions++; return sym; } };
    let object = {}, original = object;
    async function assign() {
        const value = object[key] ??= await gate;
        out(new Uint8Array([value,original[sym], conversions]));
    }
    assign().catch(e => out(new Uint8Array([e, Number(original[sym] === undefined),conversions])));
    const home = { id: 4, get go() { gets++; return function(n) { return n + this.id; }; } };
    let base = home;
    function* lookup() { return base?.[yield 17]?.(...(yield 18)); }
    const cursor = lookup();
    if (cursor.next().value !== 17) throw 2;
"#;
const ADVANCE: &str = r#"
    object = {};
    out(new Uint8Array([cursor.next('go').value, gets, conversions]));
    Object.defineProperty(home,'go',{ value() { return 100; } });
    base = {};
"#;
const SETTLE: &str = "out(new Uint8Array([cursor.next([3]).value,gets])); settle(8);";
const REJECT: &str = "out(new Uint8Array([cursor.next([3]).value,gets])); reject(13);";
const OBSERVE: &str = "out(new Uint8Array([object[sym] === undefined, original[sym] === undefined, gets, conversions]));";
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
        assert_eq!(record.tag, 39);
        assert_eq!(&record.payload, payload);
    }
}

fn seed(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_optional_chains_and_logical_assignment_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 39,
        }],
    )
    .unwrap();
    for source in [SEED, ADVANCE, SETTLE, REJECT, OBSERVE] {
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
        "advance" => ("parked", "advanced", &[&[18, 1, 1]]),
        "settle" => ("advanced", "settled", &[&[7, 1], &[8, 8, 1]]),
        "reject" => ("advanced", "rejected", &[&[7, 1], &[13, 1, 1]]),
        "observe-settled" => ("settled", "observed", &[&[1, 0, 1, 1]]),
        "observe-rejected" => ("rejected", "observed", &[&[1, 1, 1, 1]]),
        "old-bare" => ("parked", "settled", &[&[42], &[1, 1, 12, 5]]),
        "old-retained" => ("parked", "settled", &[&[1, 1, 12, 5]]),
        _ => panic!("unknown replay action {action}"),
    };
    let format = match action {
        "old-bare" => "38",
        "old-retained" => "38+consumer-invoke-1",
        _ => OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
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
            "advance" => ADVANCE,
            "settle" => SETTLE,
            "reject" => REJECT,
            "observe-settled" | "observe-rejected" => OBSERVE,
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
    let path = env::var_os("PIGIRON_CHAIN39_DB").unwrap();
    let action = env::var("PIGIRON_CHAIN39_ACTION").unwrap();
    let budget = env::var("PIGIRON_CHAIN39_BUDGET").unwrap().parse().unwrap();
    let expected = match env::var("PIGIRON_CHAIN39_EXPECT").unwrap().as_str() {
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
        .env("PIGIRON_CHAIN39_DB", path)
        .env("PIGIRON_CHAIN39_ACTION", action)
        .env("PIGIRON_CHAIN39_BUDGET", budget.to_string())
        .env("PIGIRON_CHAIN39_EXPECT", expected)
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
fn optional_call_and_reference_write_resume_once_across_three_cold_deliveries() {
    let initial = cold::Fixture::new();
    seed(&initial.path());
    for actions in [
        ["advance", "settle", "observe-settled"],
        ["advance", "reject", "observe-rejected"],
    ] {
        let control = cold::Fixture::new();
        let restored = cold::Fixture::new();
        for fixture in [&control, &restored] {
            fs::copy(initial.path(), fixture.path()).unwrap();
        }
        for action in actions {
            let before = points(&restored.path());
            let work = replay(&control.path(), action, ALLOWANCE, Expected::Quiescent);
            child(&restored.path(), action, work - 1, "short");
            assert_eq!(points(&restored.path()), before);
            assert_eq!(child(&restored.path(), action, work, "exact"), work);
            assert_eq!(points(&control.path()), points(&restored.path()));
        }
    }
}
#[test]
fn frozen_v38_checkpoints_replay_exactly_without_readmission() {
    for (action, bytes, file, parked, settled, work) in [
        (
            "old-bare",
            include_bytes!("support/optional-chains-and-logical-assignment/v38-bare.sqlite")
                .as_slice(),
            "72247f7cf83cd1218435a8f560d7186aeadeb73f19677c2d3b33c8cd24bf09e2",
            "0feacc7a512f758ec39fa58265d5f4419dea195f260186530b4ebe256081cd49",
            "095bb84a12478d8c6a5a754ca718b110ff1b27a391e043930bf0d4cda602c15f",
            561,
        ),
        (
            "old-retained",
            include_bytes!("support/optional-chains-and-logical-assignment/v38-retained.sqlite")
                .as_slice(),
            "888cab983669f1cfc4ed378860234cf40116ebce4ee74c774dca6e7e5c9de2c0",
            "d0045d611a9151357931353d3507121f804fd95569bd0c940ae432a0629b4b9a",
            "c54601ef3a77423f7780d714bede1053fa3f1181c5ffa714b62fa567fffafd3c",
            1794,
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
const READ_SELECTED: &str = "out(new Uint8Array([selected?.wanted + 41]));";
const WRITE_SELECTED: &str = "out(new Uint8Array([selected.wanted ||= 41]));";

fn seed_classes_at_scale(path: &Path, unrelated: u32) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_optional_chains_and_logical_assignment_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 39,
        }],
    )
    .unwrap();
    let selected = "const selected = { wanted: 0 };";
    let many = format!("for (let i=0; i < {unrelated}; i++) {{ selected['extra' + i] = i; }}");
    for source in [selected, many.as_str(), READ_SELECTED, WRITE_SELECTED] {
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
    let path = env::var_os("PIGIRON_CHAIN39_SCALE_DB").unwrap();
    let write = env::var_os("PIGIRON_CHAIN39_WRITE").unwrap() == "yes";
    let source = if write { WRITE_SELECTED } else { READ_SELECTED };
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
    assert_eq!(group.trace.outputs, [41]);
    publish(group, "read");
    assert_batch(&store, "read", &[&[41]]);
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0);
    println!(
        "logical member lookup {} {reads} {bytes} {} {} {}",
        fuel.consumed, work.read_records, work.read_bytes, work.vm_steps
    );
}

#[test]
fn selected_optional_read_and_logical_write_do_bounded_work_on_large_objects() {
    let mut baseline = None;
    for count in [1, 1024] {
        let fixture = cold::Fixture::new();
        seed_classes_at_scale(&fixture.path(), count);
        let mut results = Vec::new();
        for write in [false, true] {
            let copy = cold::Fixture::new();
            fs::copy(fixture.path(), copy.path()).unwrap();
            let result = Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "measure_class_lookup_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PIGIRON_CHAIN39_SCALE_DB", copy.path())
                .env("PIGIRON_CHAIN39_WRITE", if write { "yes" } else { "no" })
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
                .find_map(|l| l.strip_prefix("logical member lookup "))
                .unwrap();
            let costs: Vec<u64> = line
                .split_whitespace()
                .map(|value| value.parse().unwrap())
                .collect();
            assert_eq!(costs.len(), 6);
            println!(
                "profile 39 point work at {count} unrelated properties (write={write}): {costs:?}"
            );
            results.push(costs);
        }
        if let Some(previous) = &baseline {
            assert_eq!(previous, &results);
        } else {
            baseline = Some(results);
        }
    }
}
