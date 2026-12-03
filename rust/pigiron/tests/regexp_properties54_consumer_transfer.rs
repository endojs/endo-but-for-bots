//! Native profile 54 resolver replay across a process and logical transfer.
#![cfg(all(
    feature = "browser-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        transfer::LogicalCheckpoint, NextHead, Publication, StoreErrorKind, StoreGroup,
        REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        create_regexp_properties_compartment, initialize_consumer_for_profile, open_consumer,
        recover_resolver, retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress,
        Endowment, Lineage, Origin, PinEntropy, Scalar, REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE,
    },
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::RegExpProperties54;
const LINEAGE: Lineage = Lineage::new([54; 32]);
const LINEAGE_HEX: &str = "3636363636363636363636363636363636363636363636363636363636363636";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const FORMAT: &str = REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT;
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 35;
// Delivery and resolver resume, Code load, guest dispatch, and exec work
// through coercion and reading the stored source and flags.
const RECONSTRUCT: u64 = 1852;
const PREPARE: u64 = RECONSTRUCT + 53;
// Decode, Start, Init, Visit, LookEnter, Visit, Visit, Read, Member.
const CANDIDATE: u64 = PREPARE + 9;
const SAVE: u64 = CANDIDATE + 1;
const EXACT: u64 = 2099;
const ARGUMENT: Scalar<'static> = Scalar::NumberBits(42.0_f64.to_bits());
const SETUP: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const item = /(?=(\p{sc=Dsrt}))/ugd;
    const alias = item;
    const saved = item.exec;
    const start = { valueOf() { history++; return 0; } };
    const make = () => /(?=(\p{sc=Dsrt}))/ugd;
    var history = 0;
    var result;
    item.lastIndex = start;
    async function resume() {
        const value = await gate;
        out(new Uint8Array([value]));
        if (item !== alias || item.lastIndex !== start ||
            saved !== RegExp.prototype.exec ||
            Object.getPrototypeOf(alias) !== RegExp.prototype) throw 1;
        const found = saved.call(alias, "\uD801\uDC00");
        if (found[0] !== "" || found[1] !== "\uD801\uDC00" ||
            found.indices[0][0] !== 0 || found.indices[0][1] !== 0 ||
            found.indices[1][0] !== 0 || found.indices[1][1] !== 2 ||
            1 / alias.lastIndex !== Infinity || history !== 1) throw 2;
        result = found;
        out(new Uint8Array([found[0].length, found[1].length, 54]));
    }
    resume();
"#;
const CLEAR_AND_MARK: &str = "reply = undefined; out(new Uint8Array([54]));";
const VERIFY: &str = r#"
    if (item !== alias || item.exec !== saved || 1 / item.lastIndex !== Infinity ||
        history !== 1 || result[1] !== "\uD801\uDC00" || result.indices[1][1] !== 2) throw 3;
    const another = make();
    if (another === item || another.exec !== saved || another.lastIndex !== 0 ||
        another.source !== "(?=(\\p{sc=Dsrt}))" ||
        another.source !== item.source || another.flags !== "dgu") throw 4;
    out(new Uint8Array([54]));
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), FORMAT);
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn run(group: &mut impl StoreGroup, source: &str) {
    let progress = run_delivery(group, 1, source, LIMIT).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn seed(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_regexp_properties_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, CLEAR_AND_MARK, VERIFY] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    run(&mut group, SETUP);
    let pin = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([54; 16]),
        "parked",
    )
    .unwrap()
    .unwrap();
    assert_eq!(pin.serial().get(), 1);
    run(&mut group, CLEAR_AND_MARK);
    publish(group, "parked");
}

fn image(store: &SqliteStore) -> Vec<u8> {
    serde_json::to_vec(&store.export_transfer(LINEAGE_HEX).unwrap().to_json()).unwrap()
}

fn reply(store: &SqliteStore, budget: u64, short: bool) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "parked");
    assert_eq!(head.format_version, FORMAT);
    let serial = NonZeroU128::new(1).unwrap();
    let pin = recover_resolver(store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let parked = image(store);
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let result = run_resolver_delivery(&mut group, ORIGIN, &pin, ARGUMENT, budget).unwrap();
    if short {
        let DeliveryProgress::FuelExhausted { fuel } = result else {
            panic!("resolver delivery should abort at {budget}: {result:?}");
        };
        assert_eq!(fuel.schedule, REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "reply").unwrap().is_none());
        assert_eq!(image(store), parked);
        assert!(recover_resolver(store, &head, ORIGIN, serial).unwrap() == Some(pin));
        return 0;
    }

    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("retained resolver stopped at {budget}: {result:?}");
    };
    assert_eq!(fuel.schedule, REGEXP_PROPERTIES_CONSUMER_INVOKE_SCHEDULE);
    publish(group, "reply");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "reply").unwrap().unwrap();
    assert_eq!(batch.len(), 2);
    for (ordinal, (record, payload)) in batch.iter().zip([&[42][..], &[0, 2, 54][..]]).enumerate() {
        assert_eq!(
            (record.revision.as_str(), record.ordinal, record.tag),
            ("reply", ordinal as u64, TAG)
        );
        assert_eq!(record.payload, payload);
    }

    // A retained resolver can still be recovered, but its gate is claimed.
    assert!(recover_resolver(store, &head, ORIGIN, serial).unwrap() == Some(pin.clone()));
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let duplicate = run_resolver_delivery(&mut group, ORIGIN, &pin, ARGUMENT, LIMIT).unwrap();
    assert!(
        matches!(duplicate, DeliveryProgress::Quiescent { .. }),
        "{duplicate:?}"
    );
    publish(group, "duplicate");
    let head = store.snapshot().unwrap().unwrap();
    assert!(store.batch(&head, "duplicate").unwrap().is_none());

    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    run(&mut group, VERIFY);
    publish(group, "verified");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "verified").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].tag, batch[0].ordinal), (TAG, 0));
    assert_eq!(batch[0].payload, [54]);
    fuel.consumed
}

#[test]
#[ignore = "fresh process entry for profile 54 transfer"]
fn regexp54_consumer_child() {
    let path = env::var_os("PIGIRON_REGEXP54_CONSUMER_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    let step = env::var("PIGIRON_REGEXP54_CONSUMER_STEP").unwrap();
    if step == "import" {
        assert!(store.snapshot().unwrap().is_none());
        let image_file = env::var_os("PIGIRON_REGEXP54_CONSUMER_IMAGE").unwrap();
        let image = serde_json::from_slice(&fs::read(image_file).unwrap()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    } else {
        let budget = env::var("PIGIRON_REGEXP54_CONSUMER_FUEL")
            .unwrap()
            .parse()
            .unwrap();
        let short = step == "short";
        assert_eq!(reply(&store, budget, short), if short { 0 } else { budget });
    }
}

fn child(path: &Path, image: &Path, step: &str, budget: u64) {
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "regexp54_consumer_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_REGEXP54_CONSUMER_DB", path)
        .env("PIGIRON_REGEXP54_CONSUMER_IMAGE", image)
        .env("PIGIRON_REGEXP54_CONSUMER_STEP", step)
        .env("PIGIRON_REGEXP54_CONSUMER_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{step}/{budget}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn transferred_properties_consumer_matches_warm_effects_and_fuel() {
    let warm = cold::Fixture::new();
    let warm_store = SqliteStore::open(warm.path()).unwrap();
    seed(&warm_store);
    let parked = image(&warm_store);
    let parked_points = checkpoint_points::points(&warm.path());
    for budget in [0, CANDIDATE, SAVE] {
        assert_eq!(reply(&warm_store, budget, true), 0);
        assert_eq!(checkpoint_points::points(&warm.path()), parked_points);
    }
    assert_eq!(reply(&warm_store, LIMIT, false), EXACT);
    let final_image = image(&warm_store);

    let source_image = warm.path().with_extension("json");
    fs::write(&source_image, &parked).unwrap();
    let cold = cold::Fixture::new();
    let path = cold.path();
    let exported = || image(&SqliteStore::open(&path).unwrap());
    child(&path, &source_image, "import", 0);
    assert_eq!(exported(), parked);
    assert_eq!(checkpoint_points::points(&path), parked_points);

    for budget in [0, CANDIDATE, SAVE, EXACT - 1] {
        child(&path, &source_image, "short", budget);
        assert_eq!(exported(), parked);
        assert_eq!(checkpoint_points::points(&path), parked_points);
    }
    child(&path, &source_image, "reply", EXACT);
    assert_eq!(exported(), final_image);
    assert_eq!(
        checkpoint_points::points(&path),
        checkpoint_points::points(&warm.path())
    );
}

#[test]
fn transfer_rejects_relabeling_and_malformed_property_sources() {
    let warm = cold::Fixture::new();
    let store = SqliteStore::open(warm.path()).unwrap();
    seed(&store);
    let image = store.export_transfer(LINEAGE_HEX).unwrap().to_json();
    let mut malformed = image.clone();
    let prefix = b"script-regexp-source/";
    let record = malformed["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| {
            let key = entry[0][1].as_array().unwrap();
            key.len() >= prefix.len()
                && key
                    .iter()
                    .zip(prefix)
                    .all(|(actual, byte)| actual.as_u64() == Some(u64::from(*byte)))
        })
        .unwrap();
    let value = record[1].as_array_mut().unwrap();
    let offset = value
        .windows(2)
        .position(|pair| pair[0] == 0 && pair[1] == b'D')
        .unwrap();
    value[offset + 1] = serde_json::json!(b'd');
    assert!(matches!(
        LogicalCheckpoint::from_json(&malformed, LINEAGE_HEX),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));

    let mut relabeled = image;
    let predecessor = serde_json::json!("53+consumer-invoke-1");
    relabeled["head"]["formatVersion"] = predecessor.clone();
    for entry in relabeled["history"].as_array_mut().unwrap() {
        entry["head"]["formatVersion"] = predecessor.clone();
    }
    assert!(matches!(
        LogicalCheckpoint::from_json(&relabeled, LINEAGE_HEX),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
}
