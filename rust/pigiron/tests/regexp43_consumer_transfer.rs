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

const PROFILE: ScriptProfile = ScriptProfile::RegExp43;
const LINEAGE: Lineage = Lineage::new([43; 32]);
const LINEAGE_HEX: &str = "2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 43;
const SEED: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const item = /(a)(z)?/dg;
    const alias = item;
    const savedExec = item.exec;
    const history = [];
    const start = { valueOf() { history.push(43); return 1; } };
    item.lastIndex = start;
    async function resume() {
        const value = await gate;
        if (item !== alias || item.lastIndex !== start) throw 1;
        if (savedExec !== RegExp.prototype.exec ||
            Object.getPrototypeOf(alias) !== RegExp.prototype) throw 2;
        const found = savedExec.call(alias, "ba");
        if (found[0] !== "a" || found[1] !== "a" || found[2] !== undefined ||
            found.indices[1][0] !== 1 || found.indices[1][1] !== 2 ||
            found.indices[2] !== undefined) throw 3;
        if (alias.lastIndex !== 2 || history.length !== 1) throw 4;
        out(new Uint8Array([value, found.index, item.lastIndex, history[0]]));
    }
    resume();
"#;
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
    for source in [SEED, CLEAR_AND_MARK] {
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
    run(&mut group, SEED);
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
