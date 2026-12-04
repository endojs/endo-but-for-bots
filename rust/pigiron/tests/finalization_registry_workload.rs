//! Compare native Script and publication work against canonical layout-5 fixtures.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::path::Path;

use pigiron::{
    heap::{encode_value, ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{SqliteStore, SqliteWork},
    store::{NextHead, Publication, Space, StoreGroup, FINALIZATION_CELLS_FORMAT},
    vm::{create_finalization_cells_compartment, evaluate, DeliveryProgress, Evaluation},
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const COMPARTMENT: u64 = 1;
const BUDGET: u64 = 1_000_000;
const SETUP: &str = r#"
    function cleanup(value) {}
    const a = new FinalizationRegistry(cleanup);
    const b = new FinalizationRegistry(cleanup);
    const target = {};
    const token = {};
    const unrelated = {};
    const absent = {};
"#;
const SEED_SELECTED: &str = r#"
    {
        let held = 'x';
        for (let i = 0; i < 16; i++) held += held;
        a.register(target, held, token);
    }
"#;
const REGISTER: &str = "a.register(target, undefined, token);";
const MISS: &str = "a.unregister(absent);";
const TWO_HITS: &str = "a.unregister(token);";

fn run(group: &mut impl StoreGroup, script: &str) -> (Value, u64) {
    let result = evaluate(group, COMPARTMENT, script, BUDGET).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) = result else {
        panic!("unexpected Script result: {result:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-68");
    (value, fuel.consumed)
}

fn object(group: &mut impl StoreGroup, script: &str) -> ObjectId {
    let (Value::Object(id), _) = run(group, script) else {
        panic!("expected issued object: {script}");
    };
    id
}

fn publish(group: impl StoreGroup, revision: &str) {
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

fn append_rows(
    connection: &Connection,
    table: &str,
    first: u64,
    last: u64,
    prefix: &[u8],
    value: &[u8],
) {
    let rows = connection
        .execute(
            &format!(
                "INSERT INTO {table} (space, key, value)
                 WITH RECURSIVE ordinal(n) AS (
                     VALUES (?1) UNION ALL SELECT n+1 FROM ordinal WHERE n < ?2
                 )
                 SELECT ?3, unhex(hex(?4) || printf('%016x', n)), ?5 FROM ordinal"
            ),
            params![first, last, Space::Heap as u8, prefix, value],
        )
        .unwrap();
    assert_eq!(rows as u64, last - first + 1);
}

fn initialize(path: &Path, count: u64) {
    let (a, b, target, token, unrelated) = {
        let store = SqliteStore::open_finalization_cells(path).unwrap();
        let mut group = store.begin(None).unwrap();
        create_finalization_cells_compartment(&mut group, COMPARTMENT, &[]).unwrap();
        for source in [
            SETUP,
            SEED_SELECTED,
            "a;",
            "b;",
            "target;",
            "token;",
            "unrelated;",
            REGISTER,
            MISS,
            TWO_HITS,
        ] {
            let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
            install_for_profile(&mut group, COMPARTMENT, &artifact, PROFILE).unwrap();
        }
        run(&mut group, SETUP);
        assert_eq!(run(&mut group, SEED_SELECTED).0, Value::Undefined);
        let ids = (
            object(&mut group, "a;"),
            object(&mut group, "b;"),
            object(&mut group, "target;"),
            object(&mut group, "token;"),
            object(&mut group, "unrelated;"),
        );
        publish(group, "seed");
        ids
    };

    // Append only canonical triples for already issued owners and weak endpoints.
    // Ordinal 1 was issued by Script and remains the first selected registration.
    let mut connection = Connection::open(path).unwrap();
    let transaction = connection.transaction().unwrap();
    let target = encode_value(&Value::Object(target));
    for (first, last, owner, token) in [
        (2, count / 2 + 1, a, unrelated),
        (count / 2 + 2, count + 1, b, token),
    ] {
        let owner = owner.to_bytes();
        let token = encode_value(&Value::Object(token));
        let target_width = u8::try_from(target.len()).unwrap();
        let token_width = u8::try_from(token.len()).unwrap();
        let frame = [
            &[1, target_width],
            target.as_slice(),
            &[token_width],
            token.as_slice(),
            &1u32.to_be_bytes(),
        ]
        .concat();
        let cell_prefix = [&[0x20], owner.as_slice()].concat();
        let held_prefix = [&[0x21], owner.as_slice()].concat();
        let token_prefix = [&[0x22], owner.as_slice(), &[token_width], token.as_slice()].concat();
        for (table, prefix, value) in [
            ("pigiron_finalization_cell", cell_prefix, frame),
            ("pigiron_finalization_held", held_prefix, vec![0]),
            ("pigiron_finalization_cell", token_prefix, vec![1]),
        ] {
            append_rows(&transaction, table, first, last, &prefix, &value);
        }
    }
    let frontier = transaction
        .execute(
            "UPDATE pigiron_record SET value = ?1
             WHERE space = ?2 AND key = ?3 AND value = ?4",
            params![
                (count + 1).to_be_bytes(),
                Space::Allocation as u8,
                b"finalization-cell",
                1u64.to_be_bytes()
            ],
        )
        .unwrap();
    assert_eq!(frontier, 1);
    transaction.commit().unwrap();
}

fn delta(after: SqliteWork, before: SqliteWork) -> SqliteWork {
    SqliteWork {
        read_records: after.read_records - before.read_records,
        read_bytes: after.read_bytes - before.read_bytes,
        written_records: after.written_records - before.written_records,
        written_bytes: after.written_bytes - before.written_bytes,
        vm_steps: after.vm_steps - before.vm_steps,
        fullscan_steps: after.fullscan_steps - before.fullscan_steps,
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Work {
    fuel: u64,
    delivery: SqliteWork,
    commit: SqliteWork,
}

fn sample(path: &Path, previous: &str, revision: &str, script: &str, expected: Value) -> Work {
    let store = SqliteStore::open_finalization_cells(path).unwrap();
    let mut group = store.begin(Some(previous)).unwrap();
    let before = store.work();
    let (value, fuel) = run(&mut group, script);
    let after_delivery = store.work();
    assert_eq!(value, expected, "{script}");
    publish(group, revision);
    Work {
        fuel,
        delivery: delta(after_delivery, before),
        commit: delta(store.work(), after_delivery),
    }
}

// check: FINALIZE68-OPS-1, FINALIZE68-WORK-1, FINALIZE68-LAYOUT-1
#[test]
fn guest_work_and_dirty_publication_are_independent_of_unrelated_cells() {
    let mut small = None;
    for count in [1_024, 1_000_000] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        initialize(&path, count);
        let records = [
            sample(&path, "seed", "register", REGISTER, Value::Undefined),
            sample(&path, "register", "miss", MISS, Value::Bool(false)),
            sample(&path, "miss", "two-hits", TWO_HITS, Value::Bool(true)),
        ];
        for ((label, edits), record) in [("register", 4), ("miss", 0), ("two hits", 6)]
            .into_iter()
            .zip(&records)
        {
            println!("{count} unrelated cells, {label}: {record:?}");
            assert_eq!(record.delivery.written_records, edits);
            assert!(record.delivery.read_bytes < 8192);
            assert!(record.commit.read_bytes < 8192);
            assert_eq!(record.delivery.fullscan_steps, 0);
            assert_eq!(record.commit.fullscan_steps, 0);
            assert!(record.delivery.vm_steps < 10_000);
            assert!(record.commit.vm_steps < 10_000);
        }
        if let Some(small) = &small {
            assert_eq!(small, &records);
        } else {
            small = Some(records);
        }
    }
}
