//! Native retained resolver delivery across a logical RegExp checkpoint transfer.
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
        transfer::LogicalCheckpoint, NextHead, Publication, StoreGroup,
        REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        create_regexp_compartment, initialize_consumer_for_profile, open_consumer,
        recover_resolver, retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress,
        Endowment, Lineage, Origin, PinEntropy, Scalar, REGEXP_CONSUMER_INVOKE_SCHEDULE,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[path = "../browser/regexp-consumer-fixture.rs"]
mod regexp_consumer;

const PROFILE: ScriptProfile = ScriptProfile::RegExp43;
const LINEAGE: Lineage = Lineage::new([43; 32]);
const LINEAGE_HEX: &str = "2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 43;
// The marker gives the parked revision a retained batch in both stores.
const CLEAR_AND_MARK: &str = "reply = undefined; out(new Uint8Array([43]));";

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(
        group.checkpoint_format(),
        REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT
    );
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_regexp_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [regexp_consumer::SETUP, CLEAR_AND_MARK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    let run = |group: &mut _, source| {
        let progress = run_delivery(group, 1, source, LIMIT).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
    };
    run(&mut group, regexp_consumer::SETUP);
    let receipt = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([43; 16]),
        "parked",
    )
    .unwrap()
    .unwrap();
    assert_eq!(receipt.serial().get(), 1);
    run(&mut group, CLEAR_AND_MARK);
    publish(group, "parked");
}

fn reply(store: &SqliteStore, budget: u64, short: bool) -> Option<u64> {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "parked");
    assert_eq!(head.format_version, REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT);
    let pin = recover_resolver(store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
        .unwrap()
        .unwrap();
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let result = run_resolver_delivery(
        &mut group,
        ORIGIN,
        &pin,
        Scalar::NumberBits(42.0_f64.to_bits()),
        budget,
    )
    .unwrap();
    if short {
        assert!(matches!(result, DeliveryProgress::FuelExhausted { .. }));
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "reply").unwrap().is_none());
        return None;
    }

    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("retained RegExp delivery at {budget} credits: {result:?}");
    };
    assert_eq!(fuel.schedule, REGEXP_CONSUMER_INVOKE_SCHEDULE);
    publish(group, "reply");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "reply").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    let record = &batch[0];
    assert_eq!(
        (record.revision.as_str(), record.ordinal, record.tag),
        ("reply", 0, TAG)
    );
    assert_eq!(record.payload, [42, 1, 2, 43]);
    Some(fuel.consumed)
}

#[test]
#[ignore = "native subprocess entry for transfer and retained resolver delivery"]
fn consumer_child() {
    let path = env::var_os("PIGIRON_REGEXP_CONSUMER_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    match env::var("PIGIRON_REGEXP_CONSUMER_STEP").unwrap().as_str() {
        "import" => {
            assert!(store.snapshot().unwrap().is_none());
            let image_file = env::var_os("PIGIRON_REGEXP_CONSUMER_IMAGE").unwrap();
            let image = serde_json::from_slice(&fs::read(image_file).unwrap()).unwrap();
            let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
            store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
        }
        step @ ("short" | "reply") => {
            let budget = env::var("PIGIRON_REGEXP_CONSUMER_FUEL")
                .unwrap()
                .parse()
                .unwrap();
            let short = step == "short";
            assert_eq!(reply(&store, budget, short), (!short).then_some(budget));
        }
        step => panic!("unexpected consumer transfer step: {step}"),
    }
}

fn child(path: &Path, image: &Path, step: &str, budget: u64) {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "consumer_child", "--ignored", "--nocapture"])
        .env("PIGIRON_REGEXP_CONSUMER_DB", path)
        .env("PIGIRON_REGEXP_CONSUMER_IMAGE", image)
        .env("PIGIRON_REGEXP_CONSUMER_STEP", step)
        .env("PIGIRON_REGEXP_CONSUMER_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{step}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn imported_regexp_consumer_matches_warm_effects_aliases_and_fuel() {
    let warm = cold::Fixture::new();
    let source = cold::Fixture::new();
    let destination = cold::Fixture::new();
    let image = source.path().with_extension("json");
    let warm = SqliteStore::open(warm.path()).unwrap();
    seed(&warm);
    let source_store = SqliteStore::open(source.path()).unwrap();
    seed(&source_store);
    let parked = source_store.export_transfer(LINEAGE_HEX).unwrap().to_json();
    assert!(
        parked == warm.export_transfer(LINEAGE_HEX).unwrap().to_json(),
        "warm and source checkpoints differ before transfer"
    );
    drop(source_store);
    fs::write(&image, serde_json::to_vec(&parked).unwrap()).unwrap();

    let exact = reply(&warm, LIMIT, false).unwrap();
    let path = destination.path();
    let exported = || {
        SqliteStore::open(&path)
            .unwrap()
            .export_transfer(LINEAGE_HEX)
            .unwrap()
            .to_json()
    };
    child(&path, &image, "import", 0);
    assert!(exported() == parked, "import changed the parked checkpoint");
    child(&path, &image, "short", exact - 1);
    assert!(
        exported() == parked,
        "underfunded reply changed the checkpoint"
    );
    child(&path, &image, "reply", exact);
    assert!(
        exported() == warm.export_transfer(LINEAGE_HEX).unwrap().to_json(),
        "retained reply diverged from the warm checkpoint"
    );
    println!("retained RegExp delivery {exact} credits");
}

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;

#[test]
fn frozen_regexp43_consumer_replays_at_its_original_cuts() {
    const PARKED: &[u8] = include_bytes!("support/regexp43/v43-consumer.sqlite");
    const IMAGE: &[u8] = include_bytes!("support/regexp43/v43-consumer.json");
    const COST: u64 = 1_958;
    assert_eq!(
        checkpoint_points::digest(PARKED),
        "cd4967a4dca442be5c054c9b6ce86b8e04f3763099ee15b7b98965448273f9ed"
    );
    assert_eq!(
        checkpoint_points::digest(IMAGE),
        "2520c0ed11d0bf4fea9bb1c86255962b8eb9b3f84c108979cc2b82831afb6d96"
    );
    let warm = cold::Fixture::new();
    let cold = cold::Fixture::new();
    let image = warm.path().with_extension("json");
    fs::write(&image, IMAGE).unwrap();
    fs::write(warm.path(), PARKED).unwrap();
    let warm_store = SqliteStore::open(warm.path()).unwrap();
    let path = cold.path();
    let exported = || {
        serde_json::to_vec(
            &SqliteStore::open(&path)
                .unwrap()
                .export_transfer(LINEAGE_HEX)
                .unwrap()
                .to_json(),
        )
        .unwrap()
    };
    child(&path, &image, "import", 0);
    assert_eq!(exported(), IMAGE);
    child(&path, &image, "short", COST - 1);
    assert_eq!(exported(), IMAGE);
    assert_eq!(reply(&warm_store, COST, false), Some(COST));
    child(&path, &image, "reply", COST);
    assert_eq!(
        exported(),
        serde_json::to_vec(&warm_store.export_transfer(LINEAGE_HEX).unwrap().to_json()).unwrap()
    );
    let points = checkpoint_points::points(&path);
    assert_eq!(points, checkpoint_points::points(&warm.path()));
    assert_eq!(
        checkpoint_points::point_digest(&points),
        "88b686c1f8797f86b2a327e9f0d7ad5461513a5eee011ceec15f8dba4aabadb6"
    );
}
