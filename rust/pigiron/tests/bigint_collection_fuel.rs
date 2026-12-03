//! Durable iteration and mutation of wide BigInts at exact fuel boundaries.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, evaluate, DeliveryProgress, Endowment,
        Evaluation,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::ArrayPrototypeToString56;
const WIDE_BYTES: usize = 2048;
const GRANT: u64 = 1_000_000;
const TAG: u32 = 8;
const LINEAGE: &str = "bigint-collection-fuel";
const BEFORE: &str =
    "mark === 0 && union === undefined && map.size === 2 && set.size === 2 && set.has(key);";

struct Operation {
    name: &'static str,
    script: &'static str,
    after: &'static str,
}

const OPERATIONS: &[Operation] = &[
    Operation {
        name: "Map entries",
        script: "
            const row = entries.next();
            !row.done && row.value[0] === key && row.value[1] === value;
        ",
        after: "mark === 1 && entries.next().value[0] === other && map.get(key) === value;",
    },
    Operation {
        name: "Map keys",
        script: "
            const row = keys.next();
            !row.done && row.value === key;
        ",
        after: "mark === 1 && keys.next().value === other && map.get(key) === value;",
    },
    Operation {
        name: "Set entries",
        script: "
            const row = pairs.next();
            !row.done && row.value[0] === key && row.value[1] === key;
        ",
        after: "mark === 1 && pairs.next().value[0] === other && set.has(key);",
    },
    Operation {
        name: "Set deletion",
        script: "set.delete(key) && !set.has(key) && set.size === 1;",
        after: "mark === 1 && !set.has(key) && set.size === 1 && pairs.next().value[0] === other;",
    },
    Operation {
        name: "Set union",
        script: "
            union = set.union(additional);
            union.size === 3 && union.has(key) && union.has(other) && union.has(value);
        ",
        after: "
            const order = union.values();
            mark === 1 && set.size === 2 && !set.has(value) &&
                order.next().value === key && order.next().value === other &&
                order.next().value === value && order.next().done;
        ",
    },
];

fn evaluate_true(group: &mut impl StoreGroup, source: &str, budget: u64, operation: &str) -> u64 {
    let result = evaluate(group, 1, source, budget).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        result
    else {
        panic!("{operation}: {source:?} did not complete with true: {result:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

fn seed(store: &SqliteStore, operation: &Operation, script: &str, width: usize) {
    let mut group = store.begin(None).unwrap();
    create_array_prototype_to_string_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    let zeros = "0".repeat(width * 2 - 2);
    let setup = format!(
        "
            const key = 0x8{zeros}1n;
            const value = -0x9{zeros}2n;
            const other = 0xa{zeros}3n;
            const map = new Map();
            map.set(key, value);
            map.set(other, key);
            const set = new Set([key, other]);
            const additional = new Set([other, value]);
            const entries = map.entries(), keys = map.keys(), pairs = set.entries();
            let mark = 0, union;
            true;
        "
    );
    for source in [&setup, script, BEFORE, operation.after] {
        let code = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    }
    evaluate_true(&mut group, &setup, GRANT, operation.name);
    assert_eq!(group.checkpoint_format(), "56");
    publish(group, "seed");
}

fn measure(store: &SqliteStore, operation: &Operation, script: &str) -> u64 {
    let mut group = store.begin(Some("seed")).unwrap();
    let used = evaluate_true(&mut group, script, GRANT, operation.name);
    group.discard().unwrap();
    used
}

#[test]
fn wide_collection_results_and_cursor_changes_survive_exact_fuel_but_rollback_one_short() {
    for operation in OPERATIONS {
        // Stage an observable write and an outbound effect before reaching the measured
        // operation, so a late shortfall must roll both back.
        let script = format!("mark = 1; emit(new Uint8Array([1])); {}", operation.script);
        let narrow_fixture = cold::Fixture::new();
        let narrow = SqliteStore::open(narrow_fixture.path()).unwrap();
        seed(&narrow, operation, &script, 1);
        let narrow_cost = measure(&narrow, operation, &script);

        let fixture = cold::Fixture::new();
        let store = SqliteStore::open(fixture.path()).unwrap();
        seed(&store, operation, &script, WIDE_BYTES);
        let exact = measure(&store, operation, &script);
        assert!(
            exact > narrow_cost + WIDE_BYTES as u64,
            "{}: narrow {narrow_cost}, wide {exact}",
            operation.name,
        );
        let head = store.snapshot().unwrap().unwrap();
        let original = store.export_transfer(LINEAGE).unwrap().to_json();
        drop(store);

        let store = SqliteStore::open(fixture.path()).unwrap();
        let mut group = store.begin(Some(&head.revision)).unwrap();
        let result = evaluate(&mut group, 1, &script, exact - 1).unwrap();
        assert!(
            matches!(result, (DeliveryProgress::FuelExhausted { fuel }, None) if fuel.initial == exact - 1),
            "{}: expected fuel exhaustion, got {result:?}",
            operation.name,
        );
        evaluate_true(&mut group, BEFORE, GRANT, operation.name);
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert_eq!(store.export_transfer(LINEAGE).unwrap().to_json(), original);
        assert!(store.batch(&head, "done").unwrap().is_none());

        // Retrying the same group also checks that the failed attempt did not advance a
        // staged iterator cursor or leave behind changes to the Set or its union result.
        assert_eq!(
            evaluate_true(&mut group, &script, exact, operation.name),
            exact
        );
        publish(group, "done");
        drop(store);

        let store = SqliteStore::open(fixture.path()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        assert_eq!(head.revision, "done");
        let output = store.batch(&head, "done").unwrap().unwrap();
        assert_eq!(output.len(), 1, "{}", operation.name);
        assert_eq!(output[0].tag, TAG);
        assert_eq!(output[0].payload, vec![1]);
        let mut group = store.begin(Some(&head.revision)).unwrap();
        evaluate_true(&mut group, operation.after, GRANT, operation.name);
        group.discard().unwrap();
    }
}
