//! Native profile 51 persistence, typed handoff and delivery recovery.
#![cfg(all(
    feature = "native-sqlite",
    feature = "checkpoint-transfer",
    not(target_arch = "wasm32")
))]

use std::{env, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Head, NextHead, Publication, StoreErrorKind, StoreGroup},
    vm::{
        create_large_byte_views_compartment, create_typed_array_set_compartment,
        initialize_consumer_for_profile, open_consumer, recover_resolver, retain_resolver,
        run_delivery, run_resolver_delivery, DeliveryProgress, Endowment, Lineage, Origin,
        PinEntropy, Scalar,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PROFILE: ScriptProfile = ScriptProfile::TypedArraySet51;
const PRIOR: ScriptProfile = ScriptProfile::LargeByteViews50;
const LINEAGE: Lineage = Lineage::new([51; 32]);
const LINEAGE_HEX: &str = "3333333333333333333333333333333333333333333333333333333333333333";
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BUDGET: u64 = 3_000_000;
const NAME: &[u8] = b"\x07\x11TypedArray.prototype.set";

const PARK: &str = r#"
    'use strict';
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    var bytes = new Uint8Array(9000);
    var source = new Uint8Array(bytes.buffer, 4095, 130);
    var target = new Uint8Array(bytes.buffer, 4100, 130);
    bytes[4095] = 12;
    bytes[4096] = 13;
    bytes[4099] = 99;
    bytes[4100] = 14;
    bytes[4224] = 15;
    bytes[4230] = 98;
    globalThis.saved = Uint8Array.prototype.set;
    var bound = saved.bind(target);
    var captured = (function (method, view) {
        return function (value) {
            if (method !== saved || view !== target) throw 1;
            return method.call(view, [value], 1);
        };
    })(saved, target);
    var retained = {bytes, source, target, bound, captured};
    var previous = 0;
    var jobs = 0;
    function invoke(value) {
        if (saved !== Object.getPrototypeOf(Uint8Array.prototype).set ||
            target.buffer !== source.buffer || target.buffer !== bytes.buffer ||
            retained.bytes !== bytes || retained.source !== source ||
            retained.target !== target || retained.bound !== bound ||
            retained.captured !== captured) throw 2;
        if (bound(source) !== undefined || target[0] !== 12 ||
            target[1] !== 13 || target[4] !== 99 || target[5] !== 14 ||
            target[129] !== 15 || bytes[4099] !== 99 || bytes[4230] !== 98)
            throw 3;
        if (captured(value) !== undefined || bytes[4101] !== value ||
            source[6] !== value) throw 4;
        out(new Uint8Array([value, target[0], target[129], bytes[4099], bytes[4230]]));
    }
    async function resume() { invoke(await gate); }
    resume();
    out(new Uint8Array([51]));
"#;
const CLEAR: &str = "reply = undefined;";
const INVOKE: &str = "invoke(42);";
const LOAD: &str = "globalThis.saved;";
const CALL_BOUND: &str = "bound(source);";
const CALL_CAPTURED: &str = "captured(42);";
const PREVIOUS: &str = "previous = 7; out(new Uint8Array([7]));";
const LIVE: &str = r#"
    target.set({
        length: 2,
        get 0() {
            Promise.resolve(6).then(x => { jobs = x; });
            out(new Uint8Array([8]));
            return 21;
        },
        get 1() {
            if (target[0] !== 21) throw 5;
            return 22;
        }
    });
    out(new Uint8Array([target[1]]));
"#;
const LIVE_RESOURCE: &str = r#"
    target.set({
        length: 2,
        get 0() {
            Promise.resolve(6).then(x => { jobs = x; });
            out(new Uint8Array([8]));
            return 21;
        },
        get 1() {
            if (target[0] !== 21) throw 5;
            out(new Uint8Array(65536));
            return 22;
        }
    });
"#;
const CLEAN: &str = r#"
    if (previous === 7 && jobs === 0 && target[0] === 14 && target[1] === 0)
        out(new Uint8Array([9]));
"#;
const CAUGHT: &str = r#"
    const marker = {};
    try {
        target.set({
            length: 3,
            0: 31,
            get 1() {
                if (target[0] !== 31) throw 6;
                target.set([33], 2);
                throw marker;
            },
            get 2() { throw 7; }
        });
    } catch (e) {
        if (e === marker && target[0] === 31 && target[2] === 33)
            out(new Uint8Array([target[0], target[1], target[2]]));
    }
"#;
const UNCAUGHT: &str = r#"
    target.set({
        length: 3,
        0: 41,
        get 1() {
            if (target[0] !== 41) throw 8;
            out(new Uint8Array([41]));
            throw 9;
        },
        get 2() { throw 10; }
    });
    out(new Uint8Array([0]));
"#;
const AFTER_THROW: &str = r#"
    if (target[0] === 41 && source[5] === 41 && target[2] === 33)
        out(new Uint8Array([41, 33]));
"#;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn run(group: &mut impl StoreGroup, source: &str, budget: u64, profile: ScriptProfile) -> u64 {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{source}: {progress:?}");
    };
    assert_eq!(fuel.schedule, profile.schedule());
    fuel.consumed
}

fn publish(store: &SqliteStore, group: impl StoreGroup, revision: &str) -> Head {
    let format_version = group.checkpoint_format().to_owned();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    let Publication::Committed(checkpoint) = result else {
        panic!("{result:?}");
    };
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, checkpoint.revision);
    assert_eq!(head.format_version, checkpoint.format_version);
    head
}

fn outputs(store: &SqliteStore, head: &Head, revision: &str, expected: &[&[u8]]) {
    let batch = store.batch(head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
    for (ordinal, (record, bytes)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.tag, 51);
        assert_eq!(&record.payload, bytes);
    }
}

fn out() -> Endowment {
    Endowment {
        name: "out".into(),
        tag: 51,
    }
}

fn seed(store: &SqliteStore, enrolled: bool) -> Head {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    }
    create_typed_array_set_compartment(&mut group, 1, &[out()]).unwrap();
    assert_eq!(
        group.checkpoint_format(),
        if enrolled {
            "51+consumer-invoke-1"
        } else {
            "51"
        }
    );
    install(
        &mut group,
        PROFILE,
        &[
            PARK,
            CLEAR,
            INVOKE,
            LOAD,
            CALL_BOUND,
            CALL_CAPTURED,
            PREVIOUS,
            LIVE,
            LIVE_RESOURCE,
            CLEAN,
            CAUGHT,
            UNCAUGHT,
            AFTER_THROW,
        ],
    );
    run(&mut group, PARK, BUDGET, PROFILE);
    if enrolled {
        assert!(retain_resolver(
            &mut group,
            ORIGIN,
            &[114, 101, 112, 108, 121],
            PinEntropy::new([51; 16]),
            "parked",
        )
        .unwrap()
        .is_some());
        run(&mut group, CLEAR, BUDGET, PROFILE);
    }
    publish(store, group, "parked")
}

fn replay(store: &SqliteStore, enrolled: bool, budget: u64, short: bool) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    let serial = NonZeroU128::new(1).unwrap();
    let pin = enrolled.then(|| {
        recover_resolver(store, &head, ORIGIN, serial)
            .unwrap()
            .unwrap()
    });
    let mut group = if enrolled {
        open_consumer(store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some("parked")).unwrap()
    };
    let progress = if let Some(pin) = &pin {
        run_resolver_delivery(
            &mut group,
            ORIGIN,
            pin,
            Scalar::NumberBits(42.0_f64.to_bits()),
            budget,
        )
        .unwrap()
    } else {
        run_delivery(&mut group, 1, INVOKE, budget).unwrap()
    };
    let schedule = if enrolled {
        "pigiron-script-work-51+consumer-invoke-1"
    } else {
        PROFILE.schedule()
    };
    if short {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("{progress:?}");
        };
        assert_eq!(fuel.schedule, schedule);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert!(store.batch(&head, "done").unwrap().is_none());
        if let Some(pin) = pin {
            assert_eq!(
                recover_resolver(store, &head, ORIGIN, serial)
                    .unwrap()
                    .unwrap()
                    .to_bytes(),
                pin.to_bytes()
            );
        }
        return fuel.consumed;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, schedule);
    let final_head = publish(store, group, "done");
    outputs(store, &final_head, "done", &[&[42, 12, 15, 99, 98]]);
    fuel.consumed
}

#[test]
#[ignore = "launched as a fresh native process by the restart witness"]
fn typed_array_set_checkpoint_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_SET51_DB").unwrap()).unwrap();
    let enrolled = env::var("PIGIRON_SET51_FORMAT").unwrap() == "consumer";
    let exact: u64 = env::var("PIGIRON_SET51_FUEL").unwrap().parse().unwrap();
    replay(&store, enrolled, exact - 1, true);
    assert_eq!(replay(&store, enrolled, exact, false), exact);
}

fn child(db: &Path, enrolled: bool, fuel: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "typed_array_set_checkpoint_child", "--ignored"])
        .env("PIGIRON_SET51_DB", db)
        .env(
            "PIGIRON_SET51_FORMAT",
            if enrolled { "consumer" } else { "base" },
        )
        .env("PIGIRON_SET51_FUEL", fuel.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn restart_and_typed_handoff_match_uninterrupted_delivery_in_both_tuples() {
    for enrolled in [false, true] {
        let warm = Fixture::new();
        let warm_store = SqliteStore::open(warm.path()).unwrap();
        let warm_head = seed(&warm_store, enrolled);
        outputs(&warm_store, &warm_head, "parked", &[&[51]]);
        let exact = replay(&warm_store, enrolled, BUDGET, false);
        let final_head = warm_store.snapshot().unwrap().unwrap();

        let cold = Fixture::new();
        let cold_store = SqliteStore::open(cold.path()).unwrap();
        assert_eq!(seed(&cold_store, enrolled), warm_head);
        let before = checkpoint_points::points(&cold.path());
        native_point(&cold.path(), "saved", NAME);
        let refs = before
            .iter()
            .filter(|(_, _, value)| value.windows(NAME.len()).any(|part| part == NAME));
        assert!(
            refs.count() >= 3,
            "expected saved, bound and closure references"
        );

        let transfer = cold_store.export_transfer(LINEAGE_HEX).unwrap();
        let destination = Fixture::new();
        let destination_store = SqliteStore::open(destination.path()).unwrap();
        assert!(destination_store.snapshot().unwrap().is_none());
        destination_store
            .import_transfer(&transfer, LINEAGE_HEX)
            .unwrap();
        outputs(&destination_store, &warm_head, "parked", &[&[51]]);
        assert_eq!(destination_store.snapshot().unwrap(), Some(warm_head));
        assert_eq!(checkpoint_points::points(&destination.path()), before);
        drop(destination_store);
        drop(cold_store);

        for fixture in [&cold, &destination] {
            child(&fixture.path(), enrolled, exact);
            let reopened = SqliteStore::open(fixture.path()).unwrap();
            assert_eq!(reopened.snapshot().unwrap(), Some(final_head.clone()));
            outputs(&reopened, &final_head, "parked", &[&[51]]);
            outputs(&reopened, &final_head, "done", &[&[42, 12, 15, 99, 98]]);
            assert_eq!(
                checkpoint_points::points(&fixture.path()),
                checkpoint_points::points(&warm.path())
            );
        }
    }
}

#[test]
fn late_failures_rollback_and_guest_throws_publish_their_prefix() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let parked = seed(&store, false);
    let mut trial = store.begin(Some("parked")).unwrap();
    let exact = run(&mut trial, LIVE, BUDGET, PROFILE);
    trial.discard().unwrap();

    let mut group = store.begin(Some("parked")).unwrap();
    run(&mut group, PREVIOUS, BUDGET, PROFILE);
    assert!(matches!(
        run_delivery(&mut group, 1, LIVE, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.schedule == PROFILE.schedule()
    ));
    assert!(matches!(
        run_delivery(&mut group, 1, LIVE_RESOURCE, BUDGET).unwrap(),
        DeliveryProgress::ResourceExhausted {
            resource: "output-bytes",
            ..
        }
    ));
    assert_eq!(store.snapshot().unwrap(), Some(parked));
    run(&mut group, CLEAN, BUDGET, PROFILE);
    run(&mut group, CAUGHT, BUDGET, PROFILE);
    run(&mut group, UNCAUGHT, BUDGET, PROFILE);
    let thrown = publish(&store, group, "thrown");
    outputs(
        &store,
        &thrown,
        "thrown",
        &[&[7], &[9], &[31, 0, 33], &[41]],
    );
    drop(store);

    let reopened = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(reopened.snapshot().unwrap(), Some(thrown));
    let mut group = reopened.begin(Some("thrown")).unwrap();
    run(&mut group, AFTER_THROW, BUDGET, PROFILE);
    let checked = publish(&reopened, group, "checked");
    outputs(&reopened, &checked, "checked", &[&[41, 33]]);
}

#[test]
fn sqlite_failure_reopens_the_committed_head_before_retry() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let parked = seed(&store, false);
    let before = checkpoint_points::points(&fixture.path());
    drop(store);

    let connection = Connection::open(fixture.path()).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_set_page BEFORE INSERT ON pigiron_record
             WHEN NEW.space = 1 AND substr(NEW.key, 1, 1) = X'05'
             BEGIN SELECT RAISE(ABORT, 'injected Set page failure'); END;",
        )
        .unwrap();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(Some("parked")).unwrap();
    let error = run_delivery(&mut group, 1, INVOKE, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Storage);
    assert!(
        error.diagnostic.contains("injected Set page failure"),
        "{error:?}"
    );
    drop(group);
    drop(store);

    let reopened = SqliteStore::open(fixture.path()).unwrap();
    assert_eq!(reopened.snapshot().unwrap(), Some(parked.clone()));
    assert!(reopened.batch(&parked, "done").unwrap().is_none());
    assert_eq!(checkpoint_points::points(&fixture.path()), before);
    connection
        .execute_batch("DROP TRIGGER fail_set_page;")
        .unwrap();
    replay(&reopened, false, BUDGET, false);
}

const LEGACY_PARK: &str = r#"
    var oldMethod = String.prototype.charCodeAt;
    var priorBytes = new Uint8Array(104857600);
    var priorAlias = new Uint8Array(priorBytes.buffer, 4095, 2);
    priorAlias[1] = 17;
"#;
const LEGACY_LOAD: &str = "oldMethod;";
const LEGACY_CHECK: &str = r#"
    if (typeof Uint8Array.prototype.set === 'undefined' &&
        oldMethod === String.prototype.charCodeAt && oldMethod.call('A', 0) === 65 &&
        priorBytes[4096] === 17 && priorAlias.buffer === priorBytes.buffer)
        out(new Uint8Array([65, priorAlias[1]]));
"#;
const LEGACY_NAME: &[u8] = b"\x07\x11String.prototype.charCodeAt";

fn native_point(path: &Path, name: &str, encoded: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let suffix: Vec<_> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let (_, key, value) = checkpoint_points::points(path)
        .into_iter()
        .find(|(space, key, value)| {
            *space == 1 && key.ends_with(&suffix) && value.ends_with(encoded)
        })
        .unwrap();
    (key, value)
}

fn rewrite_record(path: &Path, space: u8, key: &[u8], value: &[u8]) {
    assert_eq!(
        Connection::open(path)
            .unwrap()
            .execute(
                "UPDATE pigiron_record SET value = ?1 WHERE space = ?2 AND key = ?3",
                params![value, space, key],
            )
            .unwrap(),
        1,
    );
}

#[test]
fn predecessor_handoff_preserves_grants_and_rejects_the_new_callable() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PRIOR).unwrap();
    create_large_byte_views_compartment(&mut group, 1, &[out()]).unwrap();
    install(&mut group, PRIOR, &[LEGACY_PARK, LEGACY_LOAD, LEGACY_CHECK]);
    let new = compile_artifact_for_profile(LEGACY_LOAD, PROFILE).unwrap();
    assert!(install_for_profile(&mut group, 1, &new, PRIOR).is_err());
    assert!(install_for_profile(&mut group, 1, &new, PROFILE).is_err());
    // Frozen in an independent checkout of 54ebcfe0c, before profile 51.
    for (source, digest) in [
        (
            LEGACY_PARK,
            "c7243256f6b46ffe94d86dd459448168a498a42cac18674391fcf4a6966332b9",
        ),
        (
            LEGACY_LOAD,
            "66bb667ad37b3eb7d9132ce058c8da5f93c51c52b70be7cb3a28746ec21401d5",
        ),
        (
            LEGACY_CHECK,
            "b6bb3d09cfc9927bfb0c21c116b965d121b11d0c1a2472c0d2044a8b7369f4f5",
        ),
    ] {
        let artifact = compile_artifact_for_profile(source, PRIOR).unwrap();
        assert_eq!(checkpoint_points::digest(artifact.bytes()), digest);
    }
    assert_eq!(run(&mut group, LEGACY_PARK, BUDGET, PRIOR), 1_638_446);
    let head = publish(&store, group, "legacy");
    let parked_points = checkpoint_points::points(&fixture.path());
    assert_eq!(
        checkpoint_points::point_digest(&parked_points),
        "5b5059b551ff9b124e01899e80cf21d5678d00fa9e0e7ed5ed41bccd3f16640e"
    );
    let checkpoint = store.export_transfer(LINEAGE_HEX).unwrap();

    let destination = Fixture::new();
    let transferred = SqliteStore::open(destination.path()).unwrap();
    transferred
        .import_transfer(&checkpoint, LINEAGE_HEX)
        .unwrap();
    assert_eq!(transferred.snapshot().unwrap(), Some(head.clone()));
    assert_eq!(
        checkpoint_points::points(&destination.path()),
        parked_points
    );

    let mut warm = open_consumer(&store, &head, LINEAGE).unwrap();
    let exact = run(&mut warm, LEGACY_CHECK, BUDGET, PRIOR);
    assert_eq!(exact, 97);
    warm.discard().unwrap();
    let mut cold = open_consumer(&transferred, &head, LINEAGE).unwrap();
    assert_eq!(run(&mut cold, LEGACY_CHECK, exact, PRIOR), exact);
    let done = publish(&transferred, cold, "legacy-done");
    outputs(&transferred, &done, "legacy-done", &[&[65, 17]]);
    assert_eq!(
        checkpoint_points::point_digest(&checkpoint_points::points(&destination.path())),
        "90b76d45776f4ea9e0b1af2afaa9adc2ca752c37e405df8073f2b42c258d9cc7"
    );

    let (key, mut value) = native_point(&fixture.path(), "oldMethod", LEGACY_NAME);
    value.truncate(value.len() - LEGACY_NAME.len());
    value.extend(NAME);
    drop(store);
    rewrite_record(&fixture.path(), 1, &key, &value);
    let reopened = SqliteStore::open(fixture.path()).unwrap();
    assert!(matches!(
        reopened.export_transfer(LINEAGE_HEX),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
    let mut group = open_consumer(&reopened, &head, LINEAGE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, LEGACY_LOAD, BUDGET),
        Err(error) if error.kind == StoreErrorKind::Corrupt
    ));
    group.discard().unwrap();
    assert_eq!(reopened.snapshot().unwrap(), Some(head));
}

#[test]
fn native_load_rejects_foreign_artifacts_grants_and_callable_spellings() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, true);
    let code = compile_artifact_for_profile(LOAD, PROFILE).unwrap();
    let prior = compile_artifact_for_profile(LOAD, PRIOR).unwrap();
    let wrong_source = compile_artifact_for_profile(INVOKE, PROFILE).unwrap();
    let (_, grant_key, grant) = checkpoint_points::points(&fixture.path())
        .into_iter()
        .find(|(space, key, value)| {
            *space == 3 && key.starts_with(b"admit:") && value == &code.identity()
        })
        .unwrap();
    let (name_key, saved) = native_point(&fixture.path(), "saved", NAME);

    for (space, key, original, forged) in [
        (
            2,
            code.identity().to_vec(),
            code.bytes().to_vec(),
            prior.bytes().to_vec(),
        ),
        (3, grant_key, grant, wrong_source.identity().to_vec()),
        (
            1,
            name_key.clone(),
            saved.clone(),
            b"\x07\x11Uint8Array.prototype.set".to_vec(),
        ),
        (
            1,
            name_key.clone(),
            saved.clone(),
            b"\x07\x11TypedArray.prototype.set\0".to_vec(),
        ),
        (1, name_key, saved, b"\x07\x12".to_vec()),
    ] {
        rewrite_record(&fixture.path(), space, &key, &forged);
        assert!(
            matches!(
                store.export_transfer(LINEAGE_HEX),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ),
            "forged {space} record unexpectedly transferred"
        );
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        assert!(
            matches!(
                run_delivery(&mut group, 1, LOAD, BUDGET),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ),
            "forged {space} record unexpectedly executed"
        );
        drop(group);
        rewrite_record(&fixture.path(), space, &key, &original);
    }
    assert_eq!(store.snapshot().unwrap(), Some(head));
    replay(&store, true, BUDGET, false);
}

#[test]
fn consumer_entry_point_rejects_a_wrong_tuple_before_dispatch() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, true);
    let serial = NonZeroU128::new(1).unwrap();
    let pin = recover_resolver(&store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    for format in ["51", "50+consumer-invoke-1", "51+consumer-invoke-2"] {
        let mut wrong = head.clone();
        wrong.format_version = format.into();
        assert!(matches!(
            open_consumer(&store, &wrong, LINEAGE),
            Err(error) if error.kind == StoreErrorKind::UnsupportedFormat
        ));
        assert!(matches!(
            recover_resolver(&store, &wrong, ORIGIN, serial),
            Err(error) if error.kind == StoreErrorKind::UnsupportedFormat
        ));
    }
    let mut unenrolled = store.begin(Some("parked")).unwrap();
    assert!(matches!(
        run_resolver_delivery(&mut unenrolled, ORIGIN, &pin, Scalar::Undefined, BUDGET),
        Err(error) if error.kind == StoreErrorKind::UnsupportedFormat
    ));
    unenrolled.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(head));
    replay(&store, true, BUDGET, false);
}

#[test]
fn cold_bound_and_closure_capture_reject_noncanonical_native_names() {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = seed(&store, false);
    drop(store);
    let points = checkpoint_points::points(&fixture.path());
    for (prefix, source) in [
        (b"script-bound-function/".as_slice(), CALL_BOUND),
        (b"script-scope/".as_slice(), CALL_CAPTURED),
    ] {
        let (_, key, original) = points
            .iter()
            .find(|(space, key, value)| {
                *space == 3 && key.starts_with(prefix) && value.ends_with(NAME)
            })
            .unwrap();
        let forged = [
            &original[..original.len() - NAME.len()],
            b"\x07\x11TypedArray.prototype.set\0",
        ]
        .concat();
        rewrite_record(&fixture.path(), 3, key, &forged);
        let reopened = SqliteStore::open(fixture.path()).unwrap();
        assert!(
            matches!(
                reopened.export_transfer(LINEAGE_HEX),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ),
            "forged {prefix:?} record unexpectedly transferred"
        );
        let mut group = reopened.begin(Some("parked")).unwrap();
        assert!(
            matches!(
                run_delivery(&mut group, 1, source, BUDGET),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ),
            "forged {prefix:?} record unexpectedly executed"
        );
        drop(group);
        assert_eq!(reopened.snapshot().unwrap(), Some(head.clone()));
        drop(reopened);
        rewrite_record(&fixture.path(), 3, key, original);
    }
}
