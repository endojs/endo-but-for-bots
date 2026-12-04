//! Save enumeration methods and results through a native SQLite process boundary.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

use std::{path::Path, process::Command};

use pigiron::{
    heap::Value,
    program_wire::{
        compile_artifact_for_profile, install_for_profile, ProgramError, ScriptProfile, WireError,
    },
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{
        create_object_enumeration_compartment, create_proxy_compartment, evaluate,
        DeliveryProgress, Endowment, Evaluation,
    },
};

const CANDIDATE: ScriptProfile = ScriptProfile::ObjectEnumeration63;
const PREDECESSOR: ScriptProfile = ScriptProfile::Proxy62;
const BUDGET: u64 = 100_000;
const SCHEDULE: &str = "pigiron-script-work-63";
const OUTPUT_TAG: u32 = 63;

const SAVE: &str = r#"
    const peer = new Compartment().globalThis;
    const entries = peer.Object.entries;
    const values = peer.Object.values;
    const shared = {count: 0};
    const sentinel = {};
    const symbolValue = Symbol('retained');
    const rows = entries({z: shared, 2: values, 1: entries, b: symbolValue});
    const rowAlias = rows[2];
    const list = values({one: rows, two: rowAlias, three: shared, four: 9n});
    const bomb = {
        get first() {
            shared.count++;
            out(new Uint8Array([17]));
            throw sentinel;
        },
        get later() { shared.count += 100; return shared; }
    };
    const live = {
        get first() {
            shared.count++;
            out(new Uint8Array([23]));
            return shared;
        },
        second: rows
    };
    rows[2][1] === shared && list[0] === rows;
"#;

const REPLAY: &str = r#"
    (() => {
        if (shared.count !== 0) return false;
        if (entries !== Object.entries || values !== Object.values || entries === values
            || entries.name !== 'entries' || values.name !== 'values'
            || entries.length !== 1 || values.length !== 1
            || Reflect.getPrototypeOf(entries) !== Reflect.getPrototypeOf(Object)
            || Reflect.getPrototypeOf(values) !== Reflect.getPrototypeOf(Object)) return false;
        if (rows.length !== 4 || rows[0][0] !== '1' || rows[0][1] !== entries
            || rows[1][0] !== '2' || rows[1][1] !== values
            || rows[2] !== rowAlias || rowAlias[0] !== 'z' || rowAlias[1] !== shared
            || rows[3][0] !== 'b' || rows[3][1] !== symbolValue
            || list.length !== 4 || list[0] !== rows || list[1] !== rowAlias
            || list[2] !== shared || list[3] !== 9n) return false;
        if (Reflect.getPrototypeOf(rows) !== Array.prototype
            || Reflect.getPrototypeOf(rowAlias) !== Array.prototype
            || Reflect.getPrototypeOf(list) !== Array.prototype) return false;

        let caught = false;
        try { values(bomb); } catch (error) { caught = error === sentinel; }
        if (!caught || shared.count !== 1) return false;
        const result = rows[0][1](live);
        if (shared.count !== 2 || result.length !== 2
            || result[0][0] !== 'first' || result[0][1] !== shared
            || result[1][0] !== 'second' || result[1][1] !== rows
            || result === rows || result[0] === rowAlias) return false;
        rowAlias[0] = 'retained';
        list[3] = result;
        out(new Uint8Array([31, shared.count]));
        return true;
    })();
"#;

const SETTLED: &str = r#"
    shared.count === 2 && rows[2] === rowAlias && rowAlias[0] === 'retained'
        && list[3][0][1] === shared && list[3][1][1] === rows;
"#;

const PROFILE_PROBE: &str = "typeof Object.entries + ',' + typeof Object.values;";

fn complete(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            assert_eq!(fuel.schedule, SCHEDULE);
            assert_eq!(fuel.initial, budget);
            assert_eq!(fuel.consumed + fuel.remaining, budget);
            fuel.consumed
        }
        other => panic!("unexpected delivery result for {source}: {other:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str, format: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: format.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn stopped(group: &mut impl StoreGroup, budget: u64) -> u64 {
    match evaluate(group, 1, REPLAY, budget).unwrap() {
        (DeliveryProgress::FuelExhausted { fuel }, None) => {
            assert_eq!(fuel.schedule, SCHEDULE);
            assert_eq!(fuel.initial, budget);
            assert_eq!(fuel.consumed + fuel.remaining, budget);
            fuel.consumed
        }
        other => panic!("unexpected result at budget {budget}: {other:?}"),
    }
}

// Working backward from the exact total exposes each preceding debit boundary.
fn debit_boundaries(store: &SqliteStore, revision: &str, needed: u64) -> String {
    let mut remaining = needed;
    let mut boundaries = Vec::new();
    while remaining > 0 {
        let mut group = store.begin(Some(revision)).unwrap();
        remaining = stopped(&mut group, remaining - 1);
        boundaries.push(remaining.to_string());
    }
    boundaries.join(",")
}

fn child(db: &Path, phase: &str, warm: &str) -> String {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "enumeration_checkpoint_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_ENUMERATION_DB", db)
        .env("PIGIRON_ENUMERATION_PHASE", phase)
        .env("PIGIRON_ENUMERATION_WARM", warm)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{phase}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn saved_entries_and_values_replay_across_fresh_processes() {
    let fixture = cold::Fixture::new();
    let db = fixture.path();
    let warm_output = child(&db, "provision", "");
    let warm = warm_output
        .lines()
        .find_map(|line| line.strip_prefix("enumeration fuel: "))
        .unwrap();
    child(&db, "abort", warm);
    child(&db, "replay", warm);
    child(&db, "settled", warm);
}

#[test]
#[ignore = "subprocess entry for saved_entries_and_values_replay_across_fresh_processes"]
fn enumeration_checkpoint_child() {
    let db = std::env::var_os("PIGIRON_ENUMERATION_DB").unwrap();
    let phase = std::env::var("PIGIRON_ENUMERATION_PHASE").unwrap();
    let warm = std::env::var("PIGIRON_ENUMERATION_WARM").unwrap();
    let store = SqliteStore::open(Path::new(&db)).unwrap();
    if phase == "provision" {
        let mut group = store.begin(None).unwrap();
        create_object_enumeration_compartment(
            &mut group,
            1,
            &[Endowment {
                name: "out".into(),
                tag: OUTPUT_TAG,
            }],
        )
        .unwrap();
        for source in [SAVE, REPLAY, SETTLED] {
            let artifact = compile_artifact_for_profile(source, CANDIDATE).unwrap();
            install_for_profile(&mut group, 1, &artifact, CANDIDATE).unwrap();
        }
        complete(&mut group, SAVE, BUDGET);
        publish(group, "saved", "63");

        let (needed, outputs) = {
            let mut group = cold::Observed::new(store.begin(Some("saved")).unwrap());
            let needed = complete(&mut group, REPLAY, BUDGET);
            (needed, group.trace.outputs)
        };
        assert_eq!(outputs, [17, 23, 31, 2]);
        let boundaries = debit_boundaries(&store, "saved", needed);
        println!("enumeration fuel: {needed}:{boundaries}");
        return;
    }

    let (needed, boundaries) = warm.split_once(':').unwrap();
    let needed = needed.parse::<u64>().unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "63");
    match phase.as_str() {
        "abort" => {
            assert_eq!(head.revision, "saved");
            assert_eq!(debit_boundaries(&store, "saved", needed), boundaries);
            let mut group = store.begin(Some("saved")).unwrap();
            assert_eq!(stopped(&mut group, needed - 1), needed - 1);
            publish(group, "aborted", "63");
        }
        "replay" => {
            assert_eq!(head.revision, "aborted");
            assert!(store.batch(&head, "aborted").unwrap().is_none());
            let mut group = store.begin(Some("aborted")).unwrap();
            assert_eq!(complete(&mut group, REPLAY, needed), needed);
            publish(group, "replayed", "63");
        }
        "settled" => {
            assert_eq!(head.revision, "replayed");
            let batch = store.batch(&head, "replayed").unwrap().unwrap();
            let expected = [(0, &[17][..]), (1, &[23][..]), (2, &[31, 2][..])];
            assert_eq!(batch.len(), expected.len());
            for (record, (ordinal, payload)) in batch.iter().zip(expected) {
                assert_eq!(record.ordinal, ordinal);
                assert_eq!(record.tag, OUTPUT_TAG);
                assert_eq!(record.payload, payload);
            }
            complete(&mut store.begin(Some("replayed")).unwrap(), SETTLED, BUDGET);
        }
        _ => panic!("unexpected phase {phase}"),
    }
}

#[test]
fn predecessor_lineage_stays_distinct_and_artifacts_are_profile_bound() {
    let predecessor = compile_artifact_for_profile(PROFILE_PROBE, PREDECESSOR).unwrap();
    let candidate = compile_artifact_for_profile(PROFILE_PROBE, CANDIDATE).unwrap();
    for (profile, own, foreign, format, schedule, expected) in [
        (
            PREDECESSOR,
            &predecessor,
            &candidate,
            "62",
            "pigiron-script-work-62",
            "undefined,undefined",
        ),
        (
            CANDIDATE,
            &candidate,
            &predecessor,
            "63",
            SCHEDULE,
            "function,function",
        ),
    ] {
        let fixture = cold::Fixture::new();
        let db = fixture.path();
        {
            let store = SqliteStore::open(&db).unwrap();
            let mut group = store.begin(None).unwrap();
            if profile == PREDECESSOR {
                create_proxy_compartment(&mut group, 1, &[]).unwrap();
            } else {
                create_object_enumeration_compartment(&mut group, 1, &[]).unwrap();
            }
            assert!(matches!(
                install_for_profile(&mut group, 1, foreign, profile),
                Err(ProgramError::Wire(WireError::Incompatible))
            ));
            install_for_profile(&mut group, 1, own, profile).unwrap();
            publish(group, "profile", format);
        }

        let store = SqliteStore::open(&db).unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap().format_version, format);
        if profile == PREDECESSOR {
            let mut group = store.begin(Some("profile")).unwrap();
            assert!(create_object_enumeration_compartment(&mut group, 2, &[]).is_err());
            assert_eq!(group.checkpoint_format(), "62");
        }
        let mut group = store.begin(Some("profile")).unwrap();
        let (progress, result) = evaluate(&mut group, 1, PROFILE_PROBE, BUDGET).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == schedule)
        );
        assert!(
            matches!(result, Some(Evaluation::Completed(value)) if value == Value::from(expected))
        );
    }
}
