//! Fresh-process replay of class elements and frozen profile 37 checkpoints.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreErrorKind, StoreGroup, PRIVATE_CLASS_ELEMENTS_FORMAT},
    vm::{
        create_private_class_elements_compartment, open_consumer, recover_resolver, run_delivery,
        run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin, Scalar,
    },
};

#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;
use checkpoint_points::{digest, point_digest, points};

const ALLOWANCE: u64 = 1_000_000;
const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;
const LINEAGE: Lineage = Lineage::new([38; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const OLD_RESOLVE: &str = "out(new Uint8Array([42])); reply(29);";
const SEED: &str = r#"
    let settle, reject, saved, lost, check, checkLost, held, pendingHeritage;
    const gate = new Promise((r, j) => { settle = r; reject = j; });
    async function make() {
        class C {
            get #v() { return this.#n; }
            [(check = o => #v in o, await gate)] = 11;
            set #v(v) { this.#n = v; }
            #n = 5;
            static #m() {}
            static has(o) { return #m in o; }
            bump() { return ++this.#v; }
        }
        saved = C;
        held = new C();
    }
    function* gen() {
        return class {
            #m() {}
            [(checkLost = o => #m in o, yield 3)] = 4;
        };
    }
    class Parent {
        #x;
        make(o) {
            return function* () {
                return class Inner extends (yield (#x in o)) {
                    #x;
                    has(o) { return #x in o; }
                };
            };
        }
    }
    const parent = new Parent();
    pendingHeritage = parent.make(parent)();
    if (pendingHeritage.next().value !== true) throw 8;
    lost = gen();
    if (lost.next().value !== 3) throw 9;
    make().catch(e => out(new Uint8Array([e])));
"#;
const PROBE: &str = "out(new Uint8Array([check({}), checkLost({})]));";
const SETTLE: &str = r#"
    const Child = pendingHeritage.next(Parent).value;
    const instance = new Child();
    out(new Uint8Array([instance.has(instance), instance.has(parent)]));
    try { lost.throw(7); } catch (e) { out(new Uint8Array([e, checkLost({})])); }
    settle('key');
"#;
const READ: &str =
    "out(new Uint8Array([check(held), held.bump(), held.key, saved.has(saved), saved.has({})]));";
const FOREIGN: &str = "out(new Uint8Array([saved.has({})]));";
const REJECT: &str = "reject(13);";
const ABANDONED: &str = "out(new Uint8Array([check({})]));";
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
        assert_eq!(record.tag, 38);
        assert_eq!(&record.payload, payload);
    }
}

fn seed(path: &Path) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 38,
        }],
    )
    .unwrap();
    for source in [SEED, PROBE, SETTLE, READ, FOREIGN, REJECT, ABANDONED] {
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
        "probe" => ("parked", "probed", &[&[0, 0]]),
        "settle" => ("probed", "settled", &[&[1, 0], &[7, 0]]),
        "read" => ("settled", "read", &[&[1, 6, 11, 1, 0]]),
        "foreign" => ("settled", "foreign", &[&[0]]),
        "reject" => ("probed", "rejected", &[&[13]]),
        "abandoned" => ("rejected", "read", &[&[0]]),
        "old-bare" => ("parked", "settled", &[&[42], &[1, 1, 7, 11, 18, 3]]),
        "old-retained" => ("parked", "settled", &[&[1, 1, 7, 11, 18, 3]]),
        _ => panic!("unknown replay action {action}"),
    };
    let format = match action {
        "old-bare" => "37",
        "old-retained" => "37+consumer-invoke-1",
        _ => PRIVATE_CLASS_ELEMENTS_FORMAT,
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
            "probe" => PROBE,
            "settle" => SETTLE,
            "read" => READ,
            "foreign" => FOREIGN,
            "reject" => REJECT,
            "abandoned" => ABANDONED,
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
    let path = env::var_os("PIGIRON_PRIVATE_CLASS38_DB").unwrap();
    let action = env::var("PIGIRON_PRIVATE_CLASS38_ACTION").unwrap();
    let budget = env::var("PIGIRON_PRIVATE_CLASS38_BUDGET")
        .unwrap()
        .parse()
        .unwrap();
    let expected = match env::var("PIGIRON_PRIVATE_CLASS38_EXPECT").unwrap().as_str() {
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
        .env("PIGIRON_PRIVATE_CLASS38_DB", path)
        .env("PIGIRON_PRIVATE_CLASS38_ACTION", action)
        .env("PIGIRON_PRIVATE_CLASS38_BUDGET", budget.to_string())
        .env("PIGIRON_PRIVATE_CLASS38_EXPECT", expected)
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
fn parked_private_owners_survive_wake_rollback_and_abandonment() {
    let initial = cold::Fixture::new();
    seed(&initial.path());
    for actions in [
        ["probe", "settle", "read"],
        ["probe", "reject", "abandoned"],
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
fn frozen_v37_checkpoints_replay_exactly_without_readmission() {
    for (action, bytes, file, parked, settled, work) in [
        (
            "old-bare",
            include_bytes!("support/private-class-elements/v37-bare.sqlite").as_slice(),
            "42a3313fef9b7a1944d269df5de46e8847bfc25721e17c930d33c6bd307b8e16",
            "732427076cebff36ab5d265abbf146e45bc2b348554943934a1a31ce01e825c8",
            "ad36187529fbbff30c095f8f2d203d2e84b9f4f31b01b3eb1d572a585d990b75",
            369,
        ),
        (
            "old-retained",
            include_bytes!("support/private-class-elements/v37-retained.sqlite").as_slice(),
            "426dc80282b044c08965f17f14de9f5c279a9480a612e2c7b39e8ee7dd36a70b",
            "c6e178c2671bf71c272af5b2ba7b5d94d0cb175fa5f79e6377905b65ceaa6fe2",
            "0fc979b93c0a6a0fc64f67cd8f3d4695522128240746ff917404373ddf033785",
            1743,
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

#[test]
fn missing_static_method_is_corruption_only_for_its_own_receiver() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    seed(&path);
    replay(&path, "probe", ALLOWANCE, Expected::Quiescent);
    replay(&path, "settle", ALLOWANCE, Expected::Quiescent);
    let all = points(&path);
    let scope_prefix = b"script-private-class-scope/";
    let element_prefix = b"script-private-element/";
    let keys: Vec<_> = all
        .iter()
        .filter_map(|(space, key, data)| {
            let suffix = key.strip_prefix(element_prefix.as_slice())?;
            if *space != 3 || data != &[1] || suffix.get(..3) != Some(&[0, 9, 6]) {
                return None;
            }
            let receiver = suffix.get(3..11)?;
            let scope = suffix.get(11..19)?;
            let owner_key = [scope_prefix.as_slice(), scope].concat();
            all.iter()
                .any(|(space, k, v)| *space == 3 && *k == owner_key && v.get(..8) == Some(receiver))
                .then_some(key)
        })
        .collect();
    assert_eq!(keys.len(), 1);
    let db = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM pigiron_record WHERE space=3 AND key=?1",
            [keys[0]]
        )
        .unwrap(),
        1
    );
    drop(db);
    let before = points(&path);
    child(&path, "read", ALLOWANCE, "corrupt");
    assert_eq!(points(&path), before);
    child(&path, "foreign", ALLOWANCE, "exact");
}
const READ_FIELD: &str = "out(new Uint8Array([Selected.read(Map)]));";
const HAS_FIELD: &str = "out(new Uint8Array([Selected.has(Map) ? 41 : 0]));";
const PRIVATE_ELEMENT: &[u8] = b"script-private-element/";

fn seed_classes_at_scale(path: &Path, unrelated: u32) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 38,
        }],
    )
    .unwrap();
    let selected = "class Base { constructor() { return Map; } } class Selected extends Base { #v = 41; static read(o) { return o.#v; } static has(o) { return #v in o; } } new Selected();";
    let many = format!("const retainedClasses = []; for (let i=0; i < {unrelated}; i++) {{ class Extra extends Base {{ #v = i; static other(o) {{ return o.#v; }} }} new Extra(); retainedClasses.push(Extra); }}");
    for source in [selected, many.as_str(), READ_FIELD, HAS_FIELD] {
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
    let path = env::var_os("PIGIRON_PRIVATE38_SCALE_DB").unwrap();
    let has = env::var_os("PIGIRON_PRIVATE38_HAS").unwrap() == "yes";
    let source = if has { HAS_FIELD } else { READ_FIELD };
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
        .filter(|(key, _)| key.key.starts_with(PRIVATE_ELEMENT))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(group.trace.outputs, [41]);
    publish(group, "read");
    assert_batch(&store, "read", &[&[41]]);
    let work = store.work();
    assert_eq!(work.fullscan_steps, 0);
    println!(
        "private point lookup {} {reads} {bytes} {} {} {}",
        fuel.consumed, work.read_records, work.read_bytes, work.vm_steps
    );
}

#[test]
fn selected_private_work_is_independent_of_other_brands_on_the_same_native() {
    let mut baseline = None;
    for count in [1, 256] {
        let fixture = cold::Fixture::new();
        seed_classes_at_scale(&fixture.path(), count);
        let mut results = Vec::new();
        for has in [false, true] {
            let copy = cold::Fixture::new();
            fs::copy(fixture.path(), copy.path()).unwrap();
            let result = Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "measure_class_lookup_child",
                    "--ignored",
                    "--nocapture",
                ])
                .env("PIGIRON_PRIVATE38_SCALE_DB", copy.path())
                .env("PIGIRON_PRIVATE38_HAS", if has { "yes" } else { "no" })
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
                .find_map(|l| l.strip_prefix("private point lookup "))
                .unwrap();
            let costs: Vec<u64> = line
                .split_whitespace()
                .map(|value| value.parse().unwrap())
                .collect();
            assert_eq!(costs.len(), 6);
            println!("profile 38 private work at {count} unrelated classes (has={has}): {costs:?}");
            results.push(costs);
        }
        if let Some(previous) = &baseline {
            assert_eq!(previous, &results);
        } else {
            baseline = Some(results);
        }
    }
}

#[test]
fn same_code_in_separate_compartments_keeps_distinct_brands_on_the_shared_native() {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    let source = "class Base { constructor() { return Map; } } class Stamp extends Base {
        #value = 41; static has(o) { return #value in o; } static read(o) { return o.#value; }
    }";
    let apply = "new Stamp();";
    let see = "out(new Uint8Array([Stamp.has(Map)]));";
    let set =
        "class Next extends Base { #value = 12; static read() { return Map.#value; } } new Next();";
    let read = "out(new Uint8Array([Stamp.read(Map)]));";
    for id in [1, 2] {
        create_private_class_elements_compartment(
            &mut group,
            id,
            &[Endowment {
                name: "out".into(),
                tag: 38,
            }],
        )
        .unwrap();
        for s in [source, apply, see, set, read] {
            let artifact = compile_artifact_for_profile(s, PROFILE).unwrap();
            install_for_profile(&mut group, id, &artifact, PROFILE).unwrap();
        }
    }
    for (id, s) in [(1, source), (2, source), (1, apply)] {
        assert!(matches!(
            run_delivery(&mut group, id, s, ALLOWANCE).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    publish(group, "before");
    drop(store);
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(Some("before")).unwrap();
    for (id, s) in [
        (2, see),
        (2, set),
        (1, see),
        (1, read),
        (2, see),
        (2, apply),
        (2, read),
    ] {
        let result = run_delivery(&mut group, id, s, ALLOWANCE).unwrap();
        assert!(
            matches!(result, DeliveryProgress::Quiescent { .. }),
            "{result:?}"
        );
    }
    publish(group, "after");
    assert_batch(&store, "after", &[&[0], &[1], &[41], &[0], &[41]]);
}
