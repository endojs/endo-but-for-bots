//! Native SQLite replay of Reflect handles and independently frozen profile 34.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{
        create_reflect_call_compartment, initialize_consumer_for_profile, open_consumer,
        recover_resolver, retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress,
        Endowment, Lineage, Origin, PinEntropy, Scalar,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const LINEAGE: Lineage = Lineage::new([34; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 35;
const V34_RESOLVE: &str = "reply(41);";
const V35_SEED: &str = "
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    var savedApply = Reflect.apply;
    var savedConstruct = Reflect.construct.bind(null);
    var settled = 0;
    const receiver = {base: 30};
    async function target(x, y) {
        const value = await gate;
        settled = this.base + x + y + value;
        out(new Uint8Array([settled, arguments.length]));
    }
    savedApply(target, receiver, {0: 2, 1: 3, length: 2});
";
const V35_RESOLVE: &str = "out(new Uint8Array([13])); reply(41);";
const V35_VERIFY: &str = "
    let untouched = 0;
    const sentinel = {};
    try {
        savedApply(() => { untouched++; }, null,
            {length: 2, get 0() { throw sentinel; }, get 1() { untouched++; }});
    } catch (error) {
        if (error !== sentinel) untouched++;
    }
    function F(value) { this.value = value; this.target = new.target; }
    const built = savedConstruct(F, {0: 17, length: 1});
    out(new Uint8Array([untouched, settled, built.value, built.target === F]));
";

fn publish(group: impl StoreGroup, revision: &str, format: &str) {
    assert_eq!(group.checkpoint_format(), format);
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: format.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, sources: &[&str]) {
    for &source in sources {
        let code = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(group, 1, &code, profile).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str) -> u64 {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, source, LIMIT).unwrap()
    else {
        panic!("delivery was not quiescent")
    };
    fuel.consumed
}

fn retain(group: &mut impl StoreGroup) {
    let receipt = retain_resolver(
        group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([34; 16]),
        "parked",
    )
    .unwrap()
    .unwrap();
    assert_eq!(receipt.serial().get(), 1);
    run(group, "reply = undefined;");
}

fn format(profile: u8, retained: bool) -> &'static str {
    match (profile, retained) {
        (34, false) => "34",
        (34, true) => "34+consumer-invoke-1",
        (35, false) => "35",
        (35, true) => "35+consumer-invoke-1",
        _ => unreachable!(),
    }
}

fn replay(path: &Path, profile: u8, retained: bool, budget: u64, short: bool) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let format = format(profile, retained);
    assert_eq!(head.format_version, format);
    let (result, group) = if retained {
        let pin = recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let result = run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(41.0f64.to_bits()),
            budget,
        );
        (result, group)
    } else {
        let mut group = store.begin(Some("parked")).unwrap();
        let source = if profile == 34 {
            V34_RESOLVE
        } else {
            V35_RESOLVE
        };
        let result = run_delivery(&mut group, 1, source, budget);
        (result, group)
    };
    let progress = result.unwrap();
    if short {
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(store.batch(&head, "settled").unwrap(), None);
        return 0;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("delivery was not quiescent: {progress:?}")
    };
    assert_eq!(fuel.schedule, format!("pigiron-script-work-{format}"));
    if budget != LIMIT {
        assert_eq!(fuel.consumed, budget);
    }
    publish(group, "settled", format);
    let expected: &[&[u8]] = match (profile, retained) {
        (34, _) => &[&[41, 1, 1, 1]],
        (35, false) => &[&[13], &[76, 2]],
        (35, true) => &[&[76, 2]],
        _ => unreachable!(),
    };
    assert_batch(&store, "settled", expected);
    fuel.consumed
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len());
    for (ordinal, (record, payload)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.revision, revision);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.tag, TAG);
        assert_eq!(&record.payload, payload);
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

#[path = "../src/artifact/sha256.rs"]
mod sha256;

fn digest(bytes: &[u8]) -> String {
    sha256::sha256(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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

const V34_BARE: &[u8] = include_bytes!("support/reflect-call/v34-bare.sqlite");
const V34_RETAINED: &[u8] = include_bytes!("support/reflect-call/v34-retained.sqlite");
const V34_ARTIFACT_SEED: &str = "afd5e0d33e13952009198404bad1270acaeb478d648bdb74c6a4a8db2b678edc";

#[test]
#[ignore = "fresh native SQLite process entry"]
fn checkpoint_child() {
    let path = env::var_os("PIGIRON_REFLECT_DB").unwrap();
    let profile = env::var("PIGIRON_REFLECT_PROFILE")
        .unwrap()
        .parse()
        .unwrap();
    let budget = env::var("PIGIRON_REFLECT_BUDGET").unwrap().parse().unwrap();
    let retained = env::var("PIGIRON_REFLECT_RETAINED").unwrap() == "1";
    let action = env::var("PIGIRON_REFLECT_ACTION").unwrap();
    if action == "verify" {
        let store = SqliteStore::open(&path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        let mut group = if retained {
            open_consumer(&store, &head, LINEAGE).unwrap()
        } else {
            store.begin(Some("settled")).unwrap()
        };
        run(&mut group, V35_VERIFY);
        publish(group, "verified", format(profile, retained));
        assert_batch(&store, "verified", &[&[0, 76, 17, 1]]);
    } else {
        let fuel = replay(
            Path::new(&path),
            profile,
            retained,
            budget,
            action == "short",
        );
        println!("work {fuel}");
    }
}

fn child(path: &Path, profile: u8, retained: bool, budget: u64, action: &str) -> u64 {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "checkpoint_child", "--ignored", "--nocapture"])
        .env("PIGIRON_REFLECT_DB", path)
        .env("PIGIRON_REFLECT_PROFILE", profile.to_string())
        .env("PIGIRON_REFLECT_BUDGET", budget.to_string())
        .env("PIGIRON_REFLECT_RETAINED", u8::from(retained).to_string())
        .env("PIGIRON_REFLECT_ACTION", action)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{profile} {action}: {stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("work "))
        .map_or(0, |fuel| fuel.parse().unwrap())
}

#[test]
fn independently_frozen_v34_replays_exactly_without_recompilation() {
    for retained in [false, true] {
        let (bytes, checkpoint, delivery_artifact, committed, fuel) = if retained {
            (
                V34_RETAINED,
                "7c8c9058a82d720d04bf617e71450dcede31390adb259d5475e2a01e02120315",
                "64614234324a07077d862b81b9e2e4122f7f9ad5afbd8afb0bc4181d0408f44d",
                "8584d82522e55f077228816f0c7fe5fe78838a3f539734bf95915151d4df5d61",
                1622,
            )
        } else {
            (
                V34_BARE,
                "543513d7e87b397c4231b023bf51e4e02c4402d369fddd09ce095d62586a92b0",
                "04fed93eda73a4092a8ef1860619033749feb4d97db71fc062c13a0eb093ca07",
                "a2704d7265bfe1d1d9413f2b80a644852ca8b6a7fe7e05b03110550ac44bdf2c",
                330,
            )
        };
        assert_eq!(digest(bytes), checkpoint);
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        fs::write(&path, bytes).unwrap();
        let before = points(&path);
        assert_eq!(
            before
                .iter()
                .filter(|(space, _, _)| *space == 2)
                .map(|(_, _, bytes)| digest(bytes))
                .collect::<Vec<_>>(),
            [delivery_artifact, V34_ARTIFACT_SEED]
        );
        child(&path, 34, retained, fuel - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, 34, retained, fuel, "commit"), fuel);
        assert_eq!(point_digest(&points(&path)), committed);
    }
}

fn seed_v35(path: &Path, retained: bool) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::ReflectCall;
    if retained {
        initialize_consumer_for_profile(&mut group, LINEAGE, profile).unwrap();
    }
    create_reflect_call_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let delivery = if retained {
        "reply = undefined;"
    } else {
        V35_RESOLVE
    };
    install(&mut group, profile, &[V35_SEED, delivery, V35_VERIFY]);
    run(&mut group, V35_SEED);
    if retained {
        retain(&mut group);
    }
    publish(group, "parked", format(35, retained));
}

#[test]
fn cold_v35_replay_retains_arguments_receivers_and_saved_handles() {
    for retained in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed_v35(&path, retained);
        let before = points(&path);
        let control = cold::Fixture::new();
        let control_path = control.path();
        fs::copy(&path, &control_path).unwrap();
        let exact = replay(&control_path, 35, retained, LIMIT, false);
        child(&path, 35, retained, exact - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, 35, retained, exact, "commit"), exact);
        assert_eq!(points(&path), points(&control_path));
        child(&path, 35, retained, LIMIT, "verify");
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn retained_transfer_preserves_v34_and_v35_identity_and_records() {
    let lineage = "22".repeat(32);
    for profile in [34, 35] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        if profile == 34 {
            fs::write(&path, V34_RETAINED).unwrap();
        } else {
            seed_v35(&path, true);
        }
        let store = SqliteStore::open(&path).unwrap();
        let image = store.export_transfer(&lineage).unwrap();
        let destination = cold::Fixture::new();
        let destination_store = SqliteStore::open(destination.path()).unwrap();
        destination_store.import_transfer(&image, &lineage).unwrap();
        assert_eq!(
            destination_store
                .export_transfer(&lineage)
                .unwrap()
                .to_json(),
            image.to_json()
        );
        let exact = replay(&path, profile, true, LIMIT, false);
        child(&destination.path(), profile, true, exact, "commit");
        assert_eq!(points(&destination.path()), points(&path));
        if profile == 35 {
            child(&destination.path(), profile, true, LIMIT, "verify");
        }
    }
}

#[test]
fn artifact_envelope_and_admission_reject_cross_profile_reuse() {
    use pigiron::program_wire::{load_artifact, ProgramError, WireError};

    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_reflect_call_compartment(&mut group, 1, &[]).unwrap();
    let source = "Reflect.ownKeys({});";
    let old = compile_artifact_for_profile(source, ScriptProfile::DerivedClasses).unwrap();
    let new = compile_artifact_for_profile(source, ScriptProfile::ReflectCall).unwrap();
    assert_eq!(&new.bytes()[8..20], &[2, 0, 35, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert_ne!(&old.bytes()[24..56], &new.bytes()[24..56]);
    assert_ne!(old.identity(), new.identity());
    assert!(matches!(
        install_for_profile(&mut group, 1, &old, ScriptProfile::ReflectCall),
        Err(ProgramError::Wire(WireError::Incompatible))
    ));
    for offset in [8, 11, 12, 13, 19] {
        let mut invalid = new.bytes().to_vec();
        invalid[offset] ^= 1;
        assert!(matches!(
            load_artifact(&invalid),
            Err(WireError::Incompatible)
        ));
    }
    install_for_profile(&mut group, 1, &new, ScriptProfile::ReflectCall).unwrap();
    run(&mut group, source);
}

#[cfg(feature = "browser-cli")]
#[test]
fn retained_checkpoint_rejects_cross_tuple_and_unregistered_saved_native_names() {
    use pigiron::store::{transfer::LogicalCheckpoint, StoreErrorKind};
    use serde_json::json;

    let fixture = cold::Fixture::new();
    fs::write(fixture.path(), V34_RETAINED).unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let lineage = "22".repeat(32);
    let image = store.export_transfer(&lineage).unwrap().to_json();

    let mut wrong_tuple = image.clone();
    wrong_tuple["head"]["formatVersion"] = json!("35+consumer-invoke-1");
    for entry in wrong_tuple["history"].as_array_mut().unwrap() {
        entry["head"]["formatVersion"] = json!("35+consumer-invoke-1");
    }
    assert_eq!(
        LogicalCheckpoint::from_json(&wrong_tuple, &lineage)
            .err()
            .expect("v34 artifact rejected under the v35 tuple")
            .kind,
        StoreErrorKind::Corrupt
    );

    wrong_tuple["head"]["formatVersion"] = json!("35+consumer-invoke-2");
    assert_eq!(
        LogicalCheckpoint::from_json(&wrong_tuple, &lineage)
            .err()
            .expect("unregistered tuple rejected before reading history")
            .kind,
        StoreErrorKind::UnsupportedFormat
    );

    for name in [b"Reflect.apply".as_slice(), b"Reflect.construct"] {
        let mut wrong_name = image.clone();
        let saved = wrong_name["points"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry[1] == json!(b"\x0a\x03\x07\x11Reflect.ownKeys".as_slice()))
            .expect("frozen saved ownKeys value");
        saved[1] = json!([b"\x0a\x03\x07\x11".as_slice(), name].concat());
        assert_eq!(
            LogicalCheckpoint::from_json(&wrong_name, &lineage)
                .err()
                .expect("v35 manifest name rejected under v34")
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn resource_failure_rolls_back_getter_effects_output_and_jobs_before_retry() {
    const SEED: &str = "var oversize = true; var tally = 0; var called = 0;";
    const ENABLE: &str = "oversize = false;";
    const RETRY: &str = "
        const list = {
            get length() {
                tally += 2;
                Promise.resolve().then(() => { out(new Uint8Array([tally])); });
                return oversize ? 65537 : 1;
            },
            get 0() { tally += 3; return 7; },
        };
        out(new Uint8Array([11]));
        try { Reflect.apply(value => { called += value; }, null, list); }
        catch (e) { tally += 100; }
        out(new Uint8Array([tally, called]));
    ";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_reflect_call_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    install(
        &mut group,
        ScriptProfile::ReflectCall,
        &[SEED, ENABLE, RETRY],
    );
    run(&mut group, SEED);
    publish(group, "ready", "35");
    let head = store.snapshot().unwrap().unwrap();
    let before = points(&path);
    let mut group = store.begin(Some("ready")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, RETRY, LIMIT).unwrap(),
        DeliveryProgress::ResourceExhausted {
            resource: "reflect-list-elements",
            ..
        }
    ));
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_eq!(points(&path), before);
    assert_eq!(store.batch(&head, "retried").unwrap(), None);

    let mut group = store.begin(Some("ready")).unwrap();
    run(&mut group, ENABLE);
    run(&mut group, RETRY);
    publish(group, "retried", "35");
    assert_batch(&store, "retried", &[&[11], &[5, 7], &[5]]);
}

#[test]
fn sqlite_reopen_rejects_unregistered_formats_and_v35_names_in_v34() {
    use pigiron::store::StoreErrorKind;

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(&path, V34_BARE).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "UPDATE pigiron_meta SET version = '35+consumer-invoke-2'",
        [],
    )
    .unwrap();
    assert_eq!(
        SqliteStore::open(&path)
            .err()
            .expect("unregistered SQLite execution format")
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    db.execute("UPDATE pigiron_meta SET version = '34'", [])
        .unwrap();
    let old = b"\x0a\x03\x07\x11Reflect.ownKeys";
    let new = b"\x0a\x03\x07\x11Reflect.apply";
    assert_eq!(
        db.execute(
            "UPDATE pigiron_record SET value = ?1 WHERE space = 1 AND value = ?2",
            rusqlite::params![new.as_slice(), old.as_slice()],
        )
        .unwrap(),
        1
    );
    drop(db);
    let store = SqliteStore::open(&path).unwrap();
    let before = store.snapshot().unwrap().unwrap();
    let damaged = points(&path);
    let mut group = store.begin(Some("parked")).unwrap();
    assert_eq!(
        run_delivery(&mut group, 1, V34_RESOLVE, LIMIT)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    drop(group);
    assert_eq!(store.snapshot().unwrap().unwrap(), before);
    assert_eq!(points(&path), damaged);
    assert_eq!(store.batch(&before, "settled").unwrap(), None);
}
