//! Native resume witnesses for profile 47's held compound identifier references.
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Publication, Space, Store, StoreErrorKind, StoreGroup},
    vm::{create_bigint_arithmetic_compartment, evaluate, DeliveryProgress, Endowment, Evaluation},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;
use rusqlite::{params, Connection};

const PROFILE: ScriptProfile = ScriptProfile::BigIntArithmetic47;
const FORMAT: &str = "47";
const SCHEDULE: &str = "pigiron-script-work-47";
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 47;

const PARK: &str = r#"
    var reply, deny, readLocal;
    let lexical = 11n;
    globalThis.removed = 5n;
    globalThis.resultMap = new Map();
    const gate = new Promise(function (resolve, reject) { reply = resolve; deny = reject; });
    async function local() {
        let x = 7n;
        let y = 3n;
        readLocal = function () { return [x, y]; };
        try {
            const answer = x += (y *= await gate);
            out(new Uint8Array([answer === 13n && x === 13n && y === 6n ? 11 : 0]));
        } catch (e) {
            out(new Uint8Array([e === 8 && x === 7n && y === 3n ? 21 : 0]));
        }
    }
    async function globalLexical() {
        try {
            lexical += await gate;
            let boundary = 0xffffffffn;
            resultMap.set(++boundary, 3n);
            out(new Uint8Array([lexical === 13n ? 12 : 0]));
        } catch (e) {
            out(new Uint8Array([e === 8 && lexical === 11n ? 22 : 0]));
        }
    }
    async function removedProperty() {
        try {
            removed += await gate;
            out(new Uint8Array([0]));
        } catch (e) {
            out(new Uint8Array([e === 8 ? 23 : e instanceof ReferenceError ? 13 : 0]));
        }
    }
    local(); globalLexical(); removedProperty();
    true;
"#;
const REMOVE: &str = "delete globalThis.removed;";
const ACCEPT: &str = "reply(2n); true;";
const REJECT: &str = "deny(8); true;";
const PARKED: &str = r#"
    (function () {
        const local = readLocal();
        return local[0] === 7n && local[1] === 3n && lexical === 11n &&
            !("removed" in globalThis) && resultMap.size === 0;
    })();
"#;
const SETTLED: &str = r#"
    (function () {
        const local = readLocal();
        return local[0] === 13n && local[1] === 6n && lexical === 13n &&
            !("removed" in globalThis) && resultMap.get(0x100000000n) === 3n &&
            !resultMap.has(4294967296);
    })();
"#;

fn yes(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            assert_eq!(fuel.schedule, SCHEDULE);
            fuel.consumed
        }
        other => panic!("evaluate {source:?} at {budget}: {other:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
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

fn seed(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_bigint_arithmetic_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [PARK, REMOVE, ACCEPT, REJECT, PARKED, SETTLED] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    yes(&mut group, PARK, LIMIT);
    publish(group, "parked");
    let mut group = store.begin(Some("parked")).unwrap();
    yes(&mut group, REMOVE, LIMIT);
    yes(&mut group, PARKED, LIMIT);
    publish(group, "removed");
}

fn resume(store: &impl Store, accept: bool, exact: u64) {
    let source = if accept { ACCEPT } else { REJECT };
    let starting_head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&starting_head.revision)).unwrap();
    for budget in [0, exact - 1] {
        assert!(matches!(
            evaluate(&mut group, 1, source, budget).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        yes(&mut group, PARKED, LIMIT);
        assert!(store.batch(&starting_head, "resumed").unwrap().is_none());
    }
    assert_eq!(yes(&mut group, source, exact), exact);
    yes(&mut group, if accept { SETTLED } else { PARKED }, LIMIT);
    publish(group, "resumed");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "resumed").unwrap().unwrap();
    let expected = if accept { [11, 12, 13] } else { [21, 22, 23] };
    assert_eq!(batch.len(), expected.len());
    for (ordinal, (record, code)) in batch.iter().zip(expected).enumerate() {
        assert_eq!(record.tag, TAG);
        assert_eq!(record.ordinal, ordinal as u64);
        assert_eq!(record.payload, [code]);
    }

    let mut group = store.begin(Some("resumed")).unwrap();
    yes(&mut group, if accept { SETTLED } else { PARKED }, LIMIT);
    group.discard().unwrap();
}

#[test]
#[ignore = "fresh native process for profile 47 compound reference resume"]
fn bigint_arithmetic_resume_child() {
    let path = env::var_os("PIGIRON_BIGINT47_CHECKPOINT").unwrap();
    let store = SqliteStore::open(path).unwrap();
    let accept = env::var("PIGIRON_BIGINT47_REPLY").unwrap().parse().unwrap();
    let exact = env::var("PIGIRON_BIGINT47_BUDGET")
        .unwrap()
        .parse()
        .unwrap();
    resume(&store, accept, exact);
    println!("profile 47 exact cold outcome checked");
}

fn cold_resume(path: &Path, accept: bool, exact: u64) {
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "bigint_arithmetic_resume_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_BIGINT47_CHECKPOINT", path)
        .env("PIGIRON_BIGINT47_REPLY", accept.to_string())
        .env("PIGIRON_BIGINT47_BUDGET", exact.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success()
            && stdout
                .lines()
                .any(|line| line == "profile 47 exact cold outcome checked"),
        "cold accept={accept} at {exact}: {stdout}\n{}",
        String::from_utf8_lossy(&result.stderr),
    );
}

#[test]
fn compound_identifier_references_resume_in_order_and_keep_the_strict_final_write() {
    for accept in [true, false] {
        let memory = MemoryStore::new();
        seed(&memory);
        let mut calibration = memory.begin(Some("removed")).unwrap();
        let exact = yes(
            &mut calibration,
            if accept { ACCEPT } else { REJECT },
            LIMIT,
        );
        calibration.discard().unwrap();
        resume(&memory, accept, exact);

        let fixture = Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        seed(&store);
        drop(store);
        cold_resume(&path, accept, exact);
    }
}

#[test]
fn corrupt_held_reference_slots_fail_before_resumed_publication() {
    const PREFIX: &[u8] = b"script-async-binding-reference/";
    for defect in ["offset", "tag", "order", "scope"] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let store = SqliteStore::open(&path).unwrap();
        seed(&store);
        let before = store.snapshot().unwrap().unwrap();
        drop(store);

        let mut db = Connection::open(&path).unwrap();
        let tx = db.transaction().unwrap();
        let mut records: Vec<(Vec<u8>, Vec<u8>)> = {
            let mut query = tx
                .prepare(
                    "SELECT key, value FROM pigiron_record
                    WHERE space = ?1 AND substr(key, 1, ?2) = ?3 ORDER BY key",
                )
                .unwrap();
            query
                .query_map(
                    params![Space::Execution as u8, PREFIX.len(), PREFIX],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        assert_eq!(records.len(), 4);
        let local: Vec<_> = records
            .iter()
            .enumerate()
            .filter_map(|(index, (_, bytes))| (bytes.len() == 13 && bytes[4] == 0).then_some(index))
            .collect();
        assert_eq!(local.len(), 2);
        let [first, second] = <[usize; 2]>::try_from(local).unwrap();
        assert_eq!(
            &records[first].0[..PREFIX.len() + 8],
            &records[second].0[..PREFIX.len() + 8],
        );
        match defect {
            "offset" => records[first].1[..4].copy_from_slice(&u32::MAX.to_be_bytes()),
            "tag" => {
                let (_, global) = records
                    .iter_mut()
                    .find(|(_, bytes)| bytes.len() == 5)
                    .unwrap();
                assert_eq!(global[4], 1);
                global[4] = 3;
            }
            "order" => {
                let old = records[first].1.clone();
                records[first].1 = records[second].1.clone();
                records[second].1 = old;
            }
            "scope" => records[first].1[5..13].fill(0),
            _ => unreachable!(),
        }
        for (key, body) in records {
            assert_eq!(
                tx.execute(
                    "UPDATE pigiron_record SET value = ?1 WHERE space = ?2 AND key = ?3",
                    params![body, Space::Execution as u8, key]
                )
                .unwrap(),
                1,
            );
        }
        tx.commit().unwrap();
        drop(db);

        let reopened = SqliteStore::open(&path).unwrap();
        let mut group = reopened.begin(Some("removed")).unwrap();
        let error = evaluate(&mut group, 1, ACCEPT, LIMIT).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{defect}: {error:?}");
        assert_eq!(reopened.snapshot().unwrap(), Some(before.clone()));
        assert!(reopened.batch(&before, "resumed").unwrap().is_none());
    }
}
