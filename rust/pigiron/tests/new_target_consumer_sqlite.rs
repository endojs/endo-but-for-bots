//! Retained resolver delivery to a suspended lexical new.target arrow.

#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        NextHead, Publication, StoreErrorKind, StoreGroup,
        NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        create_new_target_compartment, initialize_consumer_for_profile, open_consumer,
        recover_resolver, retain_resolver, run_delivery, run_resolver_delivery, DeliveryProgress,
        Endowment, Lineage, Origin, PinEntropy, Scalar,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::NewTarget;
const LINEAGE: Lineage = Lineage::new([33; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 33;
const TARGET: &[u8] = b"script-arrow-new-target/";
const FRAME: &[u8] = b"script-async-frame/";

const CLEAR: &str = "reply = undefined;";

const SEED: &str = "
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    function emit(byte) { out(new Uint8Array([byte])); }
    function F() { return () => new.target; }
    function Delayed() {
        return async () => {
            const value = await gate;
            const nested = () => new.target;
            if (nested() !== Delayed) throw 101;
            emit(value);
        };
    }
    async function control() {
        await gate;
        if (new.target !== undefined) throw 102;
        emit(13);
    }
    new Delayed()();
    control();
";

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(store: &SqliteStore, scale: bool) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_new_target_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let extra = "globalThis.unrelated = []; for (let i = 0; i < 500; i++) unrelated.push(new F());";
    for source in [SEED, extra, CLEAR] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    for source in [SEED].into_iter().chain(scale.then_some(extra)) {
        assert!(matches!(
            run_delivery(&mut group, 1, source, LIMIT).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    let receipt = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([33; 16]),
        "saved",
    )
    .unwrap()
    .unwrap();
    assert_eq!(receipt.serial().get(), 1);
    assert!(matches!(
        run_delivery(&mut group, 1, CLEAR, LIMIT).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "saved");
}

fn reply(store: &SqliteStore, fuel: u64, action: &str) -> Option<u64> {
    let head = store.snapshot().unwrap().unwrap();
    let pin = recover_resolver(store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
        .unwrap()
        .unwrap();
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let result = run_resolver_delivery(
        &mut group,
        ORIGIN,
        &pin,
        Scalar::NumberBits(42.0f64.to_bits()),
        fuel,
    );
    match action {
        "short" => {
            assert!(matches!(
                result.unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            group.discard().unwrap();
            return None;
        }
        "corrupt" => {
            assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
            return None;
        }
        "commit" => {}
        _ => panic!("unknown action {action}"),
    }
    let DeliveryProgress::Quiescent { fuel: charged } = result.unwrap() else {
        panic!("reply failed at {fuel}");
    };
    assert_eq!(charged.schedule, "pigiron-script-work-33+consumer-invoke-1");
    if fuel != LIMIT {
        assert_eq!(charged.consumed, fuel);
    }
    publish(group, "reply");
    let committed = store.snapshot().unwrap().unwrap();
    let output = store.batch(&committed, "reply").unwrap().unwrap();
    assert_eq!(output.len(), 2);
    for (ordinal, (record, byte)) in output.iter().zip([42, 13]).enumerate() {
        assert_eq!(
            (
                record.revision.as_str(),
                record.ordinal,
                record.tag,
                record.payload.as_slice()
            ),
            ("reply", ordinal as u64, TAG, &[byte][..]),
        );
    }
    Some(charged.consumed)
}

#[test]
#[ignore = "runtime-only fresh process entry"]
fn retained_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_NT_CONSUMER_DB").unwrap()).unwrap();
    let fuel = env::var("PIGIRON_NT_CONSUMER_FUEL")
        .unwrap()
        .parse()
        .unwrap();
    let action = env::var("PIGIRON_NT_CONSUMER_ACTION").unwrap();
    reply(&store, fuel, &action);
}

fn child(path: &Path, fuel: u64, action: &str) {
    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "retained_child", "--ignored", "--nocapture"])
        .env("PIGIRON_NT_CONSUMER_DB", path)
        .env("PIGIRON_NT_CONSUMER_FUEL", fuel.to_string())
        .env("PIGIRON_NT_CONSUMER_ACTION", action)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{action}\n{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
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

#[test]
fn cold_retained_delivery_matches_warm_reply_and_ignores_unrelated_captures() {
    let warm = cold::Fixture::new();
    let warm_store = SqliteStore::open(warm.path()).unwrap();
    seed(&warm_store, false);
    let exact = reply(&warm_store, LIMIT, "commit").unwrap();
    for scale in [false, true] {
        let cold = cold::Fixture::new();
        let store = SqliteStore::open(cold.path()).unwrap();
        seed(&store, scale);
        let before_head = store.snapshot().unwrap().unwrap();
        let before = points(&cold.path());
        assert_eq!(
            before
                .iter()
                .filter(|(_, key, _)| key.starts_with(TARGET))
                .count(),
            if scale { 501 } else { 1 }
        );
        assert_eq!(
            before
                .iter()
                .filter(|(_, key, _)| key.starts_with(FRAME))
                .count(),
            2
        );
        child(&cold.path(), exact - 1, "short");
        assert_eq!(store.snapshot().unwrap().unwrap(), before_head);
        assert_eq!(points(&cold.path()), before);
        assert!(store.batch(&before_head, "reply").unwrap().is_none());
        child(&cold.path(), exact, "commit");
        let after = points(&cold.path());
        assert!(!after.iter().any(|(_, key, _)| key.starts_with(FRAME)));
        if !scale {
            assert_eq!(store.snapshot().unwrap(), warm_store.snapshot().unwrap());
            assert_eq!(after, points(&warm.path()));
        }
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn sqlite_transfer_validates_retained_async_owner_and_publishes_exact_image() {
    let source = cold::Fixture::new();
    let destination = cold::Fixture::new();
    let source_store = SqliteStore::open(source.path()).unwrap();
    let destination_store = SqliteStore::open(destination.path()).unwrap();
    seed(&source_store, false);
    let original = points(&source.path());
    let (space, key, header) = original
        .iter()
        .filter(|(_, key, _)| key.starts_with(FRAME))
        .find(|(_, _, header)| {
            original
                .iter()
                .any(|(_, key, _)| key.as_slice() == [TARGET, &header[40..48]].concat())
        })
        .expect("saved async arrow with a lexical target");
    let lineage = "21".repeat(32);
    let image = source_store.export_transfer(&lineage).unwrap();
    let db = rusqlite::Connection::open(source.path()).unwrap();
    let replace = |value: &[u8]| {
        db.execute(
            "UPDATE pigiron_record SET value = ?3 WHERE space = ?1 AND key = ?2",
            rusqlite::params![space, key, value],
        )
        .unwrap();
    };
    let other_callee = original
        .iter()
        .find(|(_, other, _)| other.starts_with(FRAME) && other != key)
        .map(|(_, _, bytes)| &bytes[40..48])
        .unwrap();
    let mut wrong_code = header.clone();
    wrong_code[0] ^= 1;
    let mut wrong_owner = header.clone();
    wrong_owner[40..48].copy_from_slice(other_callee);
    for corrupt in [wrong_code, wrong_owner] {
        replace(&corrupt);
        let error = source_store.export_transfer(&lineage).err().unwrap();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        let head = source_store.snapshot().unwrap().unwrap();
        let damaged = points(&source.path());
        child(&source.path(), LIMIT, "corrupt");
        assert_eq!(source_store.snapshot().unwrap().unwrap(), head);
        assert_eq!(points(&source.path()), damaged);
        assert_eq!(destination_store.snapshot().unwrap(), None);
        assert!(points(&destination.path()).is_empty());
    }
    replace(header);
    assert_eq!(points(&source.path()), original);
    destination_store.import_transfer(&image, &lineage).unwrap();
    assert_eq!(
        destination_store
            .export_transfer(&lineage)
            .unwrap()
            .to_json(),
        image.to_json()
    );
    let exact = reply(&source_store, LIMIT, "commit").unwrap();
    child(&destination.path(), exact, "commit");
    assert_eq!(points(&source.path()), points(&destination.path()));
}
