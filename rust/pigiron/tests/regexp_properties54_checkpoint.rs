//! SQLite delivery, rollback, and replay for native property escapes.
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, path::Path, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        Change, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup,
        REGEXP_PROPERTIES_FORMAT,
    },
    vm::{create_regexp_properties_compartment, run_delivery, DeliveryProgress, Endowment},
};

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::RegExpProperties54;
const LIMIT: u64 = 1_000_000;
const TAG: u32 = 35;
const SETUP: &str = r#"
    globalThis.history = "";
    globalThis.start = { valueOf() { history += "v"; return 0; } };
    globalThis.make = function () { return /(?=(\p{sc=Dsrt}))/ugd; };
    globalThis.item = make();
    globalThis.alias = item;
    globalThis.saved = RegExp.prototype.exec;
    item.lastIndex = start;
"#;
const EXECUTE: &str = r#"
    if (item !== alias || item.lastIndex !== start || item.exec !== saved ||
        saved !== RegExp.prototype.exec ||
        Object.getPrototypeOf(alias) !== RegExp.prototype) throw 1;
    const descriptor = Object.getOwnPropertyDescriptor(alias, "lastIndex");
    if (descriptor.value !== start || !descriptor.writable ||
        descriptor.enumerable || descriptor.configurable) throw 2;
    const input = "\uD801\uDC00";
    const found = saved.call(alias, { toString() { history += "s"; return input; } });
    if (found.length !== 2 || found[0] !== "" || found[1] !== input ||
        found.input !== input || found.index !== 0 || found.groups !== undefined ||
        found.indices.groups !== undefined || found.indices[0] === found.indices[1] ||
        found.indices[0][0] !== 0 || found.indices[0][1] !== 0 ||
        found.indices[1][0] !== 0 || found.indices[1][1] !== 2) throw 3;
    if (history !== "sv" || 1 / alias.lastIndex !== Infinity ||
        item.source !== "(?=(\\p{sc=Dsrt}))" || item.flags !== "dgu") throw 4;
    globalThis.result = found;
    out(new Uint8Array([found[0].length, found[1].length, alias.lastIndex]));
"#;
const VERIFY: &str = r#"
    const next = make();
    if (result[1] !== "\uD801\uDC00" || result.indices[1][1] !== 2 || history !== "sv" ||
        item !== alias || next === item || next.source !== alias.source || next.exec !== saved ||
        next.lastIndex !== 0 || next.exec("\uD801\uDC00")[1] !== result[1]) throw 5;
    out(new Uint8Array([54]));
"#;
const SEMANTICS: &str = r#"
    if (!/\p{Ll}/u.test("a") || /\P{Ll}/u.test("a") ||
        !/\p{Ll}/iu.test("a") || !/\P{Ll}/iu.test("a") ||
        /[^\p{Ll}]/iu.test("a") || /[^\P{Ll}]/iu.test("a") ||
        !/[\P{Ll}0]/iu.test("a") || /[^\P{Ll}0]/iu.test("a") ||
        !/[0\P{Ll}]/iu.test("a") || !/[\d\p{Ll}]/iu.test("4") ||
        !/[\p{Ll}\d]/iu.test("4")) throw 6;
    for (const value of ["\uD800", "\uD801\uDC00", "\u0378"]) {
        if (/\p{Any}/u.exec(value)[0] !== value || /\P{sc=Hrkt}/iu.exec(value)[0] !== value ||
            /\P{Any}/iu.test(value) || /\p{sc=Hrkt}/u.test(value)) throw 7;
    }
    if (/\p{Any}/u.test("") || /\P{sc=Hrkt}/iu.test("") ||
        !/\p{sc=Common}/u.test("ー") || !/\p{scx=Hira}/u.test("ー") ||
        /\p{sc=Hira}/u.test("ー") || !/\p{sc=Todhri}/u.test("𐗀") ||
        !/[\p{Ll}-]/u.test("-") || !/[\p{Ll}\-]/u.test("-")) throw 8;
    const alternate = /(?:(\p{Ll})b|(\p{Lu}))\2/diu.exec("aa");
    if (alternate[0] !== "aa" || alternate[1] !== undefined || alternate[2] !== "a" ||
        alternate.indices[1] !== undefined || alternate.indices[2][1] !== 1) throw 9;
    const sticky = /\p{Ll}/uy;
    const global = new RegExp("\\p{Ll}", "gu");
    sticky.lastIndex = 1;
    global.lastIndex = 1;
    if (sticky.exec("1-Aa") !== null || 1 / sticky.lastIndex !== Infinity ||
        global.exec("1-Aa").index !== 3 || global.lastIndex !== 4 ||
        RegExp(global) !== global || new RegExp(global).source !== global.source) throw 10;
    const raw = /\p{Any}/u;
    const index = { valueOf() { history += "i"; return 9; } };
    raw.lastIndex = index;
    if (raw.exec("x").index !== 0 || raw.lastIndex !== index) throw 11;
    const bad = { toString() { history += "p"; return "\\p{Alphabetic=Y}"; } };
    const flags = { toString() { history += "f"; return "u"; } };
    try {
        new RegExp(bad, flags);
        throw 12;
    } catch (error) {
        if (error.name !== "SyntaxError" || history !== "ipf") throw 13;
    }
    history = "";
    out(new Uint8Array([54]));
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    assert_eq!(group.checkpoint_format(), REGEXP_PROPERTIES_FORMAT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: REGEXP_PROPERTIES_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed(path: &Path) -> SqliteStore {
    let store = SqliteStore::open(path).unwrap();
    let mut group = store.begin(None).unwrap();
    create_regexp_properties_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in [SETUP, SEMANTICS, EXECUTE, VERIFY] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    for source in [SETUP, SEMANTICS] {
        assert!(matches!(
            run_delivery(&mut group, 1, source, LIMIT).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    publish(group, "parked");
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(
        store.batch(&head, "parked").unwrap().unwrap()[0].payload,
        [54]
    );
    store
}

fn step(store: &SqliteStore, mode: &str, budget: u64) -> u64 {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let (source, output, revision) = match mode {
        "short" | "match" | "retry" => (EXECUTE, &[0, 2, 0][..], "matched"),
        "verify" => (VERIFY, &[54][..], "verified"),
        _ => panic!("unknown restart step {mode}"),
    };
    if mode == "retry" {
        let short = run_delivery(&mut group, 1, source, budget - 1).unwrap();
        assert!(
            matches!(short, DeliveryProgress::FuelExhausted { .. }),
            "{short:?}"
        );
    }
    let progress = run_delivery(&mut group, 1, source, budget).unwrap();
    assert!(store.batch(&head, revision).unwrap().is_none());
    if mode == "short" {
        assert!(
            matches!(progress, DeliveryProgress::FuelExhausted { .. }),
            "{progress:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head));
        return 0;
    }
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{mode} stopped at {budget}: {progress:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    publish(group, revision);
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].tag, batch[0].ordinal), (TAG, 0));
    assert_eq!(batch[0].payload, output);
    fuel.consumed
}

#[test]
#[ignore = "fresh native process for property checkpoint replay"]
fn regexp54_base_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_REGEXP54_DB").unwrap()).unwrap();
    let mode = env::var("PIGIRON_REGEXP54_STEP").unwrap();
    let budget = env::var("PIGIRON_REGEXP54_BUDGET")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        step(&store, &mode, budget),
        if mode == "short" { 0 } else { budget }
    );
}

fn child(path: &Path, mode: &str, budget: u64) {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "regexp54_base_child", "--ignored", "--nocapture"])
        .env("PIGIRON_REGEXP54_DB", path)
        .env("PIGIRON_REGEXP54_STEP", mode)
        .env("PIGIRON_REGEXP54_BUDGET", budget.to_string())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{mode}/{budget}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn property_capture_and_dormant_literal_survive_cold_replay_at_exact_budget() {
    let warm = cold::Fixture::new();
    let cold = cold::Fixture::new();
    let warm_store = seed(&warm.path());
    drop(seed(&cold.path()));
    let parked = checkpoint_points::points(&warm.path());
    assert_eq!(checkpoint_points::points(&cold.path()), parked);
    let exact = step(&warm_store, "match", LIMIT);
    let matched = checkpoint_points::points(&warm.path());
    let verify_exact = step(&warm_store, "verify", LIMIT);

    for budget in [0, exact - 1] {
        child(&cold.path(), "short", budget);
        assert_eq!(checkpoint_points::points(&cold.path()), parked);
    }
    child(&cold.path(), "retry", exact);
    assert_eq!(checkpoint_points::points(&cold.path()), matched);
    child(&cold.path(), "verify", verify_exact);
    assert_eq!(
        checkpoint_points::points(&cold.path()),
        checkpoint_points::points(&warm.path())
    );
    assert_eq!(
        SqliteStore::open(cold.path()).unwrap().snapshot().unwrap(),
        warm_store.snapshot().unwrap()
    );
}

#[test]
fn malformed_property_source_cannot_publish_or_pass_the_cold_proof() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = seed(&path);
    let parked = checkpoint_points::points(&path);
    let (_, key, mut malformed) = parked
        .iter()
        .find(|(_, key, _)| key.starts_with(b"script-regexp-source/"))
        .expect("stored RegExp source")
        .clone();
    let offset = malformed
        .windows(2)
        .position(|bytes| bytes == [0, b'D'])
        .unwrap();
    malformed[offset + 1] = b'd';

    let mut group = store.begin(Some("parked")).unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(
            &[Change::Put(
                PointKey {
                    space: Space::Heap,
                    key: key.clone(),
                },
                malformed.clone(),
            )],
            &[],
        )
        .unwrap();
    group.finish_delivery().unwrap();
    let rejected = group.commit(
        NextHead {
            revision: "invalid".into(),
            format_version: REGEXP_PROPERTIES_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(rejected, Publication::Failed(ref error) if error.kind == StoreErrorKind::Corrupt),
        "{rejected:?}"
    );
    assert_eq!(checkpoint_points::points(&path), parked);
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "parked");
    drop(store);

    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "UPDATE pigiron_record SET value = ?1 WHERE space = 1 AND key = ?2",
        rusqlite::params![malformed, key],
    )
    .unwrap();
    drop(db);
    assert!(
        matches!(SqliteStore::open(&path), Err(error) if error.kind == StoreErrorKind::Corrupt)
    );
}

#[cfg(feature = "checkpoint-transfer")]
#[test]
fn typed_base_transfer_preserves_property_source_and_fuel() {
    const LINEAGE: &str = "3636363636363636363636363636363636363636363636363636363636363636";
    let warm = cold::Fixture::new();
    let warm_store = seed(&warm.path());
    let moved = cold::Fixture::new();
    let destination = SqliteStore::open(moved.path()).unwrap();
    destination
        .import_transfer(&warm_store.export_transfer(LINEAGE).unwrap(), LINEAGE)
        .unwrap();
    drop(destination);
    let parked = checkpoint_points::points(&warm.path());
    assert_eq!(checkpoint_points::points(&moved.path()), parked);

    let exact = step(&warm_store, "match", LIMIT);
    child(&moved.path(), "short", exact - 1);
    assert_eq!(checkpoint_points::points(&moved.path()), parked);
    child(&moved.path(), "match", exact);
    assert_eq!(
        checkpoint_points::points(&moved.path()),
        checkpoint_points::points(&warm.path())
    );
}
