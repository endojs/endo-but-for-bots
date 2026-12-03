//! Cold native replay of strict arguments objects and frozen profile 35.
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
#[path = "../src/artifact/sha256.rs"]
mod sha256;

const LIMIT: u64 = 1_000_000;
const LINEAGE: Lineage = Lineage::new([36; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const TAG: u32 = 36;
const RESOLVE: &str = "out(new Uint8Array([13])); reply(41);";
const CLEAR: &str = "reply = undefined;";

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
    let progress = run_delivery(group, 1, source, LIMIT).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    fuel.consumed
}

fn format(profile: u8, retained: bool) -> &'static str {
    match (profile, retained) {
        (35, false) => "35",
        (35, true) => "35+consumer-invoke-1",
        (36, false) => "36",
        (36, true) => "36+consumer-invoke-1",
        _ => unreachable!(),
    }
}

fn retain(group: &mut impl StoreGroup) {
    let receipt = retain_resolver(
        group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([36; 16]),
        "parked",
    )
    .unwrap()
    .unwrap();
    assert_eq!(receipt.serial().get(), 1);
    run(group, CLEAR);
}

fn replay(path: &Path, profile: u8, retained: bool, budget: u64, short: bool) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let format = format(profile, retained);
    assert_eq!(head.format_version, format);
    let (progress, group) = if retained {
        let pin = recover_resolver(&store, &head, ORIGIN, NonZeroU128::new(1).unwrap())
            .unwrap()
            .unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let progress = run_resolver_delivery(
            &mut group,
            ORIGIN,
            &pin,
            Scalar::NumberBits(41.0f64.to_bits()),
            budget,
        )
        .unwrap();
        (progress, group)
    } else {
        let mut group = store.begin(Some("parked")).unwrap();
        let progress = run_delivery(&mut group, 1, RESOLVE, budget).unwrap();
        (progress, group)
    };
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
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, format!("pigiron-script-work-{format}"));
    if budget != LIMIT {
        assert_eq!(fuel.consumed, budget);
    }
    publish(group, "settled", format);
    let v35 = &[41, 5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 7][..];
    let v36 = &[41, 5, 8, 1, 1, 1, 1][..];
    let settled = if profile == 35 { v35 } else { v36 };
    let expected = if retained {
        vec![settled]
    } else {
        vec![&[13][..], settled]
    };
    assert_batch(&store, "settled", &expected);
    fuel.consumed
}

fn assert_batch(store: &SqliteStore, revision: &str, expected: &[&[u8]]) {
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), expected.len(), "{batch:?}");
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

#[test]
#[ignore = "fresh native SQLite process entry"]
fn checkpoint_child() {
    let path = env::var_os("PIGIRON_ARGUMENTS_DB").unwrap();
    let profile = env::var("PIGIRON_ARGUMENTS_PROFILE")
        .unwrap()
        .parse()
        .unwrap();
    let budget = env::var("PIGIRON_ARGUMENTS_BUDGET")
        .unwrap()
        .parse()
        .unwrap();
    let retained = env::var("PIGIRON_ARGUMENTS_RETAINED").unwrap() == "1";
    let action = env::var("PIGIRON_ARGUMENTS_ACTION").unwrap();
    let path = Path::new(&path);
    let fuel = match action.as_str() {
        "park" | "park-short" | "park-fault" => park(path, retained, budget, &action),
        "verify" | "verify-short" => verify(path, retained, budget, action == "verify-short"),
        "corrupt-g1" => reject(path, "g1.next();"),
        "corrupt-g2" => reject(path, "g2.next();"),
        "corrupt-a" | "corrupt-old" => reject(path, RESOLVE),
        "corrupt-meta" => reject(path, READ_META),
        _ => replay(path, profile, retained, budget, action == "short"),
    };
    println!("work {fuel}");
}

fn child(path: &Path, profile: u8, retained: bool, budget: u64, action: &str) -> u64 {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "checkpoint_child", "--ignored", "--nocapture"])
        .env("PIGIRON_ARGUMENTS_DB", path)
        .env("PIGIRON_ARGUMENTS_PROFILE", profile.to_string())
        .env("PIGIRON_ARGUMENTS_BUDGET", budget.to_string())
        .env("PIGIRON_ARGUMENTS_RETAINED", u8::from(retained).to_string())
        .env("PIGIRON_ARGUMENTS_ACTION", action)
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
        .unwrap()
        .parse()
        .unwrap()
}

use pigiron::{store::StoreErrorKind, vm::create_arguments_object_compartment};
use rusqlite::{params, Connection};

const V36_SEED: &str = include_str!("support/arguments-object/v36-seed.js");
const PARK: &str = include_str!("support/arguments-object/v36-park.js");
const VERIFY: &str = include_str!("support/arguments-object/v36-verify.js");
const READ_META: &str = "out(new Uint8Array([saved[0]]));";

fn seed_v36(path: &Path, retained: bool) {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::ArgumentsObject;
    if retained {
        initialize_consumer_for_profile(&mut group, LINEAGE, profile).unwrap();
    }
    create_arguments_object_compartment(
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
        profile,
        &[
            V36_SEED,
            PARK,
            VERIFY,
            RESOLVE,
            CLEAR,
            "g1.next();",
            "g2.next();",
            READ_META,
        ],
    );
    run(&mut group, V36_SEED);
    publish(group, "ready", format(36, retained));
}

fn park(path: &Path, retained: bool, budget: u64, action: &str) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = if retained {
        open_consumer(&store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some("ready")).unwrap()
    };
    let progress = run_delivery(&mut group, 1, PARK, budget);
    if action != "park" {
        if action == "park-short" {
            assert!(matches!(
                progress.unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
        } else {
            assert_eq!(progress.unwrap_err().kind, StoreErrorKind::Storage);
        }
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(store.batch(&head, "parked").unwrap(), None);
        return 0;
    }
    let DeliveryProgress::Quiescent { fuel } = progress.unwrap() else {
        panic!("park failed");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-36");
    if budget != LIMIT {
        assert_eq!(fuel.consumed, budget);
    }
    if retained {
        retain(&mut group);
    }
    publish(group, "parked", format(36, retained));
    assert_batch(&store, "parked", &[&[7], &[9]]);
    fuel.consumed
}

fn verify(path: &Path, retained: bool, budget: u64, short: bool) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let mut group = if retained {
        open_consumer(&store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some("settled")).unwrap()
    };
    let progress = run_delivery(&mut group, 1, VERIFY, budget).unwrap();
    if short {
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(store.batch(&head, "verified").unwrap(), None);
        return 0;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("verify failed: {progress:?}");
    };
    publish(group, "verified", format(36, retained));
    assert_batch(
        &store,
        "verified",
        &[&[1, 21, 1, 22, 1, 1, 1, 1, 5, 1, 1, 1, 1, 1, 1, 1, 1]],
    );
    fuel.consumed
}

fn reject(path: &Path, source: &str) -> u64 {
    let store = SqliteStore::open(path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let before = points(path);
    let mut group = store.begin(Some("parked")).unwrap();
    let error = run_delivery(&mut group, 1, source, LIMIT).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error:?}");
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_eq!(points(path), before);
    assert_eq!(store.batch(&head, "settled").unwrap(), None);
    0
}

#[test]
fn cold_creation_and_settlement_rollback_match_uninterrupted_points() {
    for retained in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        seed_v36(&path, retained);
        let ready = points(&path);
        let control = cold::Fixture::new();
        let control_path = control.path();
        fs::copy(&path, &control_path).unwrap();
        let setup = park(&control_path, retained, LIMIT, "park");
        child(&path, 36, retained, setup - 1, "park-short");
        assert_eq!(points(&path), ready);

        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER reject_callee BEFORE INSERT ON pigiron_record
             WHEN NEW.space = 1 AND substr(NEW.key, 1, 1) = x'02'
             AND substr(NEW.key, 10) = x'00630061006c006c00650065'
             BEGIN SELECT RAISE(ABORT, 'injected arguments callee write'); END;",
        )
        .unwrap();
        child(&path, 36, retained, LIMIT, "park-fault");
        assert_eq!(points(&path), ready);
        db.execute_batch("DROP TRIGGER reject_callee").unwrap();
        drop(db);

        assert_eq!(child(&path, 36, retained, setup, "park"), setup);
        let parked = points(&path);
        assert_eq!(parked, points(&control_path));
        let settlement = replay(&control_path, 36, retained, LIMIT, false);
        child(&path, 36, retained, settlement - 1, "short");
        assert_eq!(points(&path), parked);
        assert_eq!(child(&path, 36, retained, settlement, "commit"), settlement);
        assert_eq!(points(&path), points(&control_path));

        let verification = verify(&control_path, retained, LIMIT, false);
        let settled = points(&path);
        child(&path, 36, retained, verification - 1, "verify-short");
        assert_eq!(points(&path), settled);
        assert_eq!(
            child(&path, 36, retained, verification, "verify"),
            verification
        );
        assert_eq!(points(&path), points(&control_path));
        println!(
            "v36 retained={retained}: park {setup}, settlement {settlement}, verify {verification}"
        );
    }
}

fn brands(points: &[Point]) -> Vec<Vec<u8>> {
    points
        .iter()
        .filter(|(space, key, value)| {
            *space == 1 && key.len() == 9 && key[0] == 1 && value == &[0x1d]
        })
        .map(|(_, key, _)| key.clone())
        .collect()
}

#[test]
fn altered_parked_cell_mutability_and_malformed_brand_fail_in_cold_process() {
    let baseline = cold::Fixture::new();
    seed_v36(&baseline.path(), false);
    park(&baseline.path(), false, LIMIT, "park");
    let parked = points(&baseline.path());
    let identities = brands(&parked);
    assert_eq!(identities.len(), 7);
    for (identity, action) in
        identities[1..5]
            .iter()
            .zip(["corrupt-g1", "corrupt-g2", "corrupt-a", "corrupt-a"])
    {
        let (space, key, value) = parked
            .iter()
            .find(|(space, key, value)| {
                *space == 3
                    && key.starts_with(b"script-scope/")
                    && key.ends_with(b"arguments")
                    && value.ends_with(&identity[1..])
            })
            .unwrap();
        assert_eq!(value[0], 2);
        let mut changed = value.clone();
        changed[0] = 3;

        let corrupt = cold::Fixture::new();
        fs::copy(baseline.path(), corrupt.path()).unwrap();
        let db = Connection::open(corrupt.path()).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value=?1 WHERE space=?2 AND key=?3",
                params![changed, space, key]
            )
            .unwrap(),
            1
        );
        drop(db);
        child(&corrupt.path(), 36, false, LIMIT, action);
    }

    let generator = &identities[1];
    let callee = callee_key(generator);
    for remove in [false, true] {
        let corrupt = cold::Fixture::new();
        fs::copy(baseline.path(), corrupt.path()).unwrap();
        let db = Connection::open(corrupt.path()).unwrap();
        let changed = if remove {
            db.execute(
                "DELETE FROM pigiron_record WHERE space=1 AND key=?1",
                params![callee],
            )
        } else {
            let mut descriptor = parked
                .iter()
                .find(|(space, key, _)| *space == 1 && *key == callee)
                .unwrap()
                .2
                .clone();
            descriptor[1] = 2;
            db.execute(
                "UPDATE pigiron_record SET value=?1 WHERE space=1 AND key=?2",
                params![descriptor, callee],
            )
        };
        assert_eq!(changed.unwrap(), 1);
        drop(db);
        child(&corrupt.path(), 36, false, LIMIT, "corrupt-g1");
    }

    for malformed in [vec![0x1du8, 0], vec![0x1du8; 65_536]] {
        let corrupt = cold::Fixture::new();
        fs::copy(baseline.path(), corrupt.path()).unwrap();
        let db = Connection::open(corrupt.path()).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value=?1 WHERE space=1 AND key=?2",
                params![malformed, identities[0]]
            )
            .unwrap(),
            1
        );
        drop(db);
        child(&corrupt.path(), 36, false, LIMIT, "corrupt-meta");
    }
}

fn callee_key(identity: &[u8]) -> Vec<u8> {
    [
        &[2][..],
        &identity[1..],
        &"callee"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>(),
    ]
    .concat()
}

#[cfg(feature = "browser-cli")]
#[test]
fn native_transfer_preserves_the_pending_and_settled_arguments_graph() {
    let lineage = "24".repeat(32);
    let retained = true;
    {
        let origin = cold::Fixture::new();
        seed_v36(&origin.path(), retained);
        park(&origin.path(), retained, LIMIT, "park");
        let store = SqliteStore::open(origin.path()).unwrap();
        let image = store.export_transfer(&lineage).unwrap();
        let destination = cold::Fixture::new();
        let target = SqliteStore::open(destination.path()).unwrap();
        target.import_transfer(&image, &lineage).unwrap();
        assert_eq!(
            target.export_transfer(&lineage).unwrap().to_json(),
            image.to_json()
        );

        let settlement = replay(&origin.path(), 36, retained, LIMIT, false);
        child(&destination.path(), 36, retained, settlement, "commit");
        assert_eq!(points(&destination.path()), points(&origin.path()));

        let returned = cold::Fixture::new();
        let returned_store = SqliteStore::open(returned.path()).unwrap();
        let image = target.export_transfer(&lineage).unwrap();
        returned_store.import_transfer(&image, &lineage).unwrap();
        assert_eq!(
            returned_store.export_transfer(&lineage).unwrap().to_json(),
            image.to_json()
        );
        let verification = verify(&origin.path(), retained, LIMIT, false);
        child(&returned.path(), 36, retained, verification, "verify");
        assert_eq!(points(&returned.path()), points(&origin.path()));
    }
}

// Frozen bytes produced by the independent profile 35 writer.
#[test]
fn frozen_v35_replays_previous_arguments_shape_and_work_without_readmission() {
    for (retained, bytes, checkpoint, delivery, parked, settled, work) in [
        (
            false,
            include_bytes!("support/arguments-object/v35-bare.sqlite").as_slice(),
            "bfd583cd64430b8e4424f6ea89654a491da50b5a5df0780c4a2b4426e06311de",
            "a84fe745179dea9e22634cbfb2270339c01b214ce28e43a85a2fae86a23d4bf3",
            "6f2126b60a02b95bd31eb2dd6e978dfbde266eb1c31aba62b5c1283989d793cd",
            "b706790af51ebd5a66ed6b94ef729ddec7d7c2a4717439d65d33d2c2a5a8c57a",
            387,
        ),
        (
            true,
            include_bytes!("support/arguments-object/v35-retained.sqlite").as_slice(),
            "a2f85aadda260e5b6a31f4f8aabb7a09ba52842585df4c130941eb9e54f5b77c",
            "d03f79ffb1ed4d8334d324921606a0c0685f874caaa4c6de9be8f7bc890eda93",
            "1e0be3a4c11edaaa38cfe744ec3db8e65572253dd3046bb025d9e85435dd1195",
            "ecaa9a91b25e1e066cfe51ca6ce2bae0eb19ee3a3e967de97bcc7af15d805d68",
            2219,
        ),
    ] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        assert_eq!(digest(bytes), checkpoint);
        fs::write(&path, bytes).unwrap();
        let before = points(&path);
        assert_eq!(point_digest(&before), parked);
        assert!(brands(&before).is_empty());
        assert_eq!(
            before
                .iter()
                .filter(|(space, _, _)| *space == 2)
                .map(|(_, _, bytes)| digest(bytes))
                .collect::<Vec<_>>(),
            [
                "8f434dbe70a8d1303f6774243534498cddc670f12dc44a23a2f5a8973b32c65f",
                delivery
            ]
        );
        child(&path, 35, retained, work - 1, "short");
        assert_eq!(points(&path), before);
        assert_eq!(child(&path, 35, retained, work, "commit"), work);
        assert_eq!(point_digest(&points(&path)), settled);
    }
}

#[test]
fn v35_rejects_v36_metadata_and_wire_envelopes() {
    use pigiron::program_wire::{load_artifact, ProgramError, WireError};

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::write(
        &path,
        include_bytes!("support/arguments-object/v35-bare.sqlite"),
    )
    .unwrap();
    let old = points(&path);
    let (_, _, cell) = old
        .iter()
        .find(|(space, key, _)| {
            *space == 3 && key.starts_with(b"script-scope/") && key.ends_with(b"arguments")
        })
        .unwrap();
    let id = &cell[cell.len() - 8..];
    let key = [&[1][..], id].concat();
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE pigiron_record SET value=x'1d' WHERE space=1 AND key=?1 AND value=x'01'",
            params![key]
        )
        .unwrap(),
        1
    );
    drop(db);
    child(&path, 35, false, LIMIT, "corrupt-old");

    let source = "function f() { return arguments; } f(1);";
    let old = compile_artifact_for_profile(source, ScriptProfile::ReflectCall).unwrap();
    let new = compile_artifact_for_profile(source, ScriptProfile::ArgumentsObject).unwrap();
    assert_eq!(&new.bytes()[8..20], &[2, 0, 36, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert_ne!(&old.bytes()[24..56], &new.bytes()[24..56]);
    for (artifact, from, to) in [
        (
            old,
            ScriptProfile::ReflectCall,
            ScriptProfile::ArgumentsObject,
        ),
        (
            new,
            ScriptProfile::ArgumentsObject,
            ScriptProfile::ReflectCall,
        ),
    ] {
        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(None).unwrap();
        match to {
            ScriptProfile::ReflectCall => {
                create_reflect_call_compartment(&mut group, 1, &[]).unwrap()
            }
            ScriptProfile::ArgumentsObject => {
                create_arguments_object_compartment(&mut group, 1, &[]).unwrap()
            }
            _ => unreachable!(),
        }
        assert!(matches!(
            install_for_profile(&mut group, 1, &artifact, to),
            Err(ProgramError::Wire(WireError::Incompatible))
        ));
        for offset in [8, 11, 12, 13, 19] {
            let mut bytes = artifact.bytes().to_vec();
            bytes[offset] ^= 1;
            assert!(matches!(
                load_artifact(&bytes),
                Err(WireError::Incompatible)
            ));
        }

        let poisoned = cold::Fixture::new();
        let path = poisoned.path();
        let (source, action) = match from {
            ScriptProfile::ReflectCall => {
                fs::write(
                    &path,
                    include_bytes!("support/arguments-object/v35-bare.sqlite"),
                )
                .unwrap();
                (RESOLVE, "corrupt-old")
            }
            ScriptProfile::ArgumentsObject => {
                seed_v36(&path, false);
                park(&path, false, LIMIT, "park");
                (READ_META, "corrupt-meta")
            }
            _ => unreachable!(),
        };
        let admitted = compile_artifact_for_profile(source, from).unwrap();
        let mut substituted = admitted.bytes().to_vec();
        assert_eq!(substituted[10], from as u8);
        substituted[10] = to as u8;
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value=?1 WHERE space=2 AND key=?2",
                params![substituted, admitted.identity().as_slice()]
            )
            .unwrap(),
            1
        );
        drop(db);
        child(&path, from as u8, false, LIMIT, action);
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_rejects_crossed_profile_tuples_and_unreachable_brand_corruption() {
    use pigiron::store::transfer::LogicalCheckpoint;
    use serde_json::{json, Value as Json};

    let lineage = "24".repeat(32);
    let reject = |image: &Json, expected| {
        assert_eq!(
            LogicalCheckpoint::from_json(image, &lineage)
                .err()
                .unwrap()
                .kind,
            expected
        );
    };
    for retained in [false, true] {
        let v36 = cold::Fixture::new();
        seed_v36(&v36.path(), retained);
        park(&v36.path(), retained, LIMIT, "park");
        let identities = brands(&points(&v36.path()));
        let unreachable = identities.last().unwrap();
        for (profile, path) in [(35, cold::Fixture::new()), (36, v36)] {
            if profile == 35 {
                let bytes: &[u8] = if retained {
                    include_bytes!("support/arguments-object/v35-retained.sqlite")
                } else {
                    include_bytes!("support/arguments-object/v35-bare.sqlite")
                };
                fs::write(path.path(), bytes).unwrap();
            }
            let store = SqliteStore::open(path.path()).unwrap();
            let image = if retained {
                store.export_transfer(&lineage).unwrap().to_json()
            } else {
                let head = store.snapshot().unwrap().unwrap();
                let revision = &head.revision;
                let batch = store.batch(&head, revision).unwrap().unwrap_or_default();
                let outputs = batch
                    .into_iter()
                    .map(|record| json!({"tag": record.tag, "payload": record.payload}))
                    .collect::<Vec<_>>();
                let batches = if outputs.is_empty() {
                    vec![]
                } else {
                    vec![json!([revision, outputs])]
                };
                let head = json!({"revision": revision, "formatVersion": head.format_version, "frontier": head.frontier, "consumer": head.consumer});
                let points = points(&path.path())
                    .into_iter()
                    .map(|(space, key, value)| json!([[space, key], value]))
                    .collect::<Vec<_>>();
                json!({"lineage": lineage, "head": head, "history": [{"head": head, "parent": null}], "points": points, "batches": batches})
            };
            assert!(LogicalCheckpoint::from_json(&image, &lineage).is_ok());
            for wrong_profile in [35, 36] {
                for wrong_retained in [false, true] {
                    if (profile, retained) == (wrong_profile, wrong_retained) {
                        continue;
                    }
                    let mut wrong = image.clone();
                    let replacement = json!(format(wrong_profile, wrong_retained));
                    wrong["head"]["formatVersion"] = replacement.clone();
                    for entry in wrong["history"].as_array_mut().unwrap() {
                        entry["head"]["formatVersion"] = replacement.clone();
                    }
                    reject(&wrong, StoreErrorKind::Corrupt);
                }
            }
            let mut wrong = image.clone();
            wrong["head"]["formatVersion"] = json!("36+consumer-invoke-2");
            reject(&wrong, StoreErrorKind::UnsupportedFormat);

            if profile == 36 {
                for invalid in [vec![0x1du8, 0], vec![0x1du8; 65_536]] {
                    let mut wrong = image.clone();
                    let record = wrong["points"]
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|entry| entry[0] == json!([1, unreachable]))
                        .unwrap();
                    record[1] = json!(invalid);
                    reject(&wrong, StoreErrorKind::Corrupt);
                }

                let callee = json!([1, callee_key(unreachable)]);
                let mut wrong = image.clone();
                let records = wrong["points"].as_array_mut().unwrap();
                let point = records.iter().position(|entry| entry[0] == callee).unwrap();
                records.remove(point);
                reject(&wrong, StoreErrorKind::Corrupt);
            } else {
                // This otherwise intact v35 image has no parked activation
                // pointing to the injected identity.
                let mut wrong = image;
                let records = wrong["points"].as_array_mut().unwrap();
                let mut key = vec![1];
                key.extend(u64::MAX.to_be_bytes());
                records.push(json!([[1, key], [0x1d]]));
                reject(&wrong, StoreErrorKind::Corrupt);
            }
        }
    }
}

#[test]
fn reading_and_branding_arguments_fetch_only_bounded_points() {
    const SEED: &str = "
        var saved = (function () { return arguments; })(7, {});
        var unrelated = [];
        var brand = Object.prototype.toString;
        var observed = false;
    ";
    const GROW: &str = "
        for (let i = 0; i < 2048; i++) {
            saved['key' + i] = {};
            unrelated[i] = {};
        }
    ";
    const READ: &str = "observed = saved[0] === 7 && brand.call(saved) === '[object Arguments]';";
    const REPORT: &str = "out(new Uint8Array([observed]));";

    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let save_large =
        "{ let text = 'x'; for (let i = 0; i < 16; i++) text += text; saved.extra = text; }";
    install(
        &mut group,
        ScriptProfile::ArgumentsObject,
        &[SEED, save_large, GROW, READ, REPORT],
    );
    run(&mut group, SEED);
    run(&mut group, save_large);
    publish(group, "small", "36");

    let observe = |revision| {
        let mut group = cold::Observed::new(store.begin(Some(revision)).unwrap());
        let work = run(&mut group, READ);
        let reads = std::mem::take(&mut group.trace.reads);
        run(&mut group, REPORT);
        assert_eq!(group.trace.outputs, [1]);
        group.discard().unwrap();
        (work, reads)
    };
    let (work, bounded) = observe("small");
    let small = points(&path);
    let identities = brands(&small);
    let [id] = identities.as_slice() else {
        panic!("expected one arguments metadata point");
    };
    assert!(bounded
        .iter()
        .any(|(key, size)| key.key == *id && *size == Some(1)));
    let descriptors = small
        .iter()
        .filter(|(space, key, _)| {
            *space == 1 && key.get(1..9) == Some(&id[1..]) && matches!(key[0], 2 | 8)
        })
        .collect::<Vec<_>>();
    assert_eq!(descriptors.len(), 6);
    assert!(descriptors
        .iter()
        .any(|(_, _, value)| value.len() > 130_000));
    let poison = descriptors
        .iter()
        .find(|(_, key, _)| *key == callee_key(id))
        .unwrap();
    let native_name = |bytes: &[u8], name: &[u8]| {
        bytes
            .windows(name.len())
            .filter(|part| *part == name)
            .count()
    };
    assert_eq!(native_name(&poison.2, b"ThrowTypeError"), 2);
    let iterator = descriptors.iter().find(|(_, key, _)| key[0] == 8).unwrap();
    assert_eq!(native_name(&iterator.2, b"Array.prototype.values"), 1);
    for (space, key, value) in &small {
        assert_eq!(native_name(key, b"ThrowTypeError"), 0, "{space} {key:?}");
        assert_eq!(
            native_name(key, b"Array.prototype.values"),
            0,
            "{space} {key:?}"
        );
        if *space == 1 && key != &poison.1 && key != &iterator.1 {
            assert_eq!(native_name(value, b"ThrowTypeError"), 0);
            assert_eq!(native_name(value, b"Array.prototype.values"), 0);
        }
    }

    let mut group = store.begin(Some("small")).unwrap();
    run(&mut group, GROW);
    publish(group, "large", "36");
    let large = points(&path);
    assert!(large.len() > small.len() + 8_000);
    assert_eq!(observe("large"), (work, bounded.clone()));
    assert!(bounded.len() < 100, "{} point reads", bounded.len());
    let largest = bounded.iter().filter_map(|(_, size)| *size).max().unwrap();
    assert!(largest < 512, "largest read {largest} bytes");
    println!(
        "read and brand: {work} work, {} point reads, largest {largest} bytes",
        bounded.len()
    );
}
