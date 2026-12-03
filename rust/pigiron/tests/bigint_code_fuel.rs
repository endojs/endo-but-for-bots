//! Native delivery-local metering for granted BigInt Code.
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
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        admit_guest_compartment, create_bigint_primitive_compartment, evaluate, DeliveryProgress,
        Evaluation,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;
use cold::Fixture;

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const SCHEDULE: &str = "pigiron-script-work-46";
const FORMAT: &str = "46";
const LIMIT: u64 = 1_000_000;
const STATE: &str = "child.globalThis.evals * 10 + child.globalThis.calls;";
const MODES: [(&str, u8); 3] = [
    (
        "(function () {
            const a = child.evaluate(first);
            return a(false) === 42;
        })();",
        11,
    ),
    (
        "(function () {
            const a = child.evaluate(first);
            const b = child.evaluate(first);
            return a(false) === 42 && b(false) === 42;
        })();",
        22,
    ),
    (
        "(function () {
            const a = child.evaluate(first);
            const b = child.evaluate(second);
            return a(false) === 42 && b(false) === 42;
        })();",
        22,
    ),
];

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64, expected: Value) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(value, expected, "{source}");
            assert_eq!(fuel.schedule, SCHEDULE);
            fuel.consumed
        }
        other => panic!("evaluate {source} at {budget}: {other:?}"),
    }
}

fn seed(store: &impl Store, token: &str) -> usize {
    let mut group = store.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
    // Both operand occurrences are in Code, but the false argument keeps them
    // dormant. Thus there are no literal, equality, or VM-slot BigInt debits.
    let granted = |identity| {
        format!(
            "evals += 1; (function (captured) {{ return function (takeBigInt) {{
                calls += 1;
                if (takeBigInt) return {token} === {token};
                return captured;
            }}; }})(42); // {identity}"
        )
    };
    let first = granted('a');
    let second = granted('b');
    let first_literal = serde_json::to_string(&first).unwrap();
    let second_literal = serde_json::to_string(&second).unwrap();
    let setup = format!(
        "globalThis.child = new Compartment();
        child.globalThis.evals = 0;
        child.globalThis.calls = 0;
        globalThis.first = {first_literal};
        globalThis.second = {second_literal};
        true;"
    );
    for source in [setup.as_str(), STATE]
        .into_iter()
        .chain(MODES.map(|(source, _)| source))
    {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    completed(&mut group, &setup, LIMIT, Value::Bool(true));
    let a = compile_artifact_for_profile(&first, PROFILE).unwrap();
    let b = compile_artifact_for_profile(&second, PROFILE).unwrap();
    assert_ne!(a.identity(), b.identity());
    assert_eq!(a.bytes().len(), b.bytes().len());
    admit_guest_compartment(&mut group, 1, "child", &a).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &b).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "parked".into(),
                format_version: FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    a.bytes().len()
}

fn run_bracket(store: &impl Store, source: &str, effects: u8, exact: u64) {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    for successful in 0..2 {
        assert!(matches!(
            evaluate(&mut group, 1, source, exact - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        completed(
            &mut group,
            STATE,
            LIMIT,
            Value::Number(f64::from(successful * effects)),
        );
        assert_eq!(
            completed(&mut group, source, exact, Value::Bool(true)),
            exact
        );
    }
    completed(
        &mut group,
        STATE,
        LIMIT,
        Value::Number(f64::from(2 * effects)),
    );
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(head));
}

fn warm_costs(store: &impl Store) -> [u64; 3] {
    MODES.map(|(source, effects)| {
        let mut calibration = store.begin(Some("parked")).unwrap();
        let exact = completed(&mut calibration, source, LIMIT, Value::Bool(true));
        calibration.discard().unwrap();
        run_bracket(store, source, effects, exact);
        exact
    })
}

#[test]
#[ignore = "fresh native process for BigInt Code work"]
fn bigint_code_fuel_child() {
    let path = env::var_os("PIGIRON_BIGINT_CODE_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    let budgets = env::var("PIGIRON_BIGINT_CODE_BUDGETS").unwrap();
    let budgets: Vec<u64> = budgets
        .split(',')
        .map(|budget| budget.parse().unwrap())
        .collect();
    assert_eq!(budgets.len(), MODES.len());
    for ((source, effects), exact) in MODES.into_iter().zip(budgets) {
        run_bracket(&store, source, effects, exact);
    }
    println!("profile 46 cold fuel brackets checked");
}

fn cold_replay(path: &Path, budgets: [u64; 3]) {
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "bigint_code_fuel_child",
            "--ignored",
            "--nocapture",
        ])
        .env("PIGIRON_BIGINT_CODE_DB", path)
        .env(
            "PIGIRON_BIGINT_CODE_BUDGETS",
            budgets.map(|value| value.to_string()).join(","),
        )
        .output()
        .unwrap();
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout)
                .lines()
                .any(|line| line == "profile 46 cold fuel brackets checked"),
        "cold BigInt Code meter at {budgets:?}: {}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
}

#[test]
fn bigints_in_granted_code_pay_expansion_once_per_distinct_artifact_per_delivery() {
    let narrow = MemoryStore::new();
    let wide = MemoryStore::new();
    let narrow_spec = "0x00000000000000001n";
    let wide_spec = "0x10000000000000001n";
    assert_eq!(narrow_spec.len(), wide_spec.len());
    let narrow_encoded = seed(&narrow, narrow_spec);
    let wide_encoded = seed(&wide, wide_spec);
    let narrow_fuel = warm_costs(&narrow);
    let wide_fuel = warm_costs(&wide);

    // Each nested grant load pays one inherited credit per started
    // 64-byte block. Expansion pays per byte once per distinct artifact.
    // Each of the two operand references grows from one sign byte plus one
    // four-byte limb to one sign byte plus three limbs.
    assert_eq!(wide_encoded - narrow_encoded, 8);
    let encoded_delta =
        u64::try_from(wide_encoded.div_ceil(64) - narrow_encoded.div_ceil(64)).unwrap();
    let expanded_delta = 2 * (3 - 1) * 4;
    assert_eq!(
        std::array::from_fn::<_, 3, _>(|index| wide_fuel[index] - narrow_fuel[index]),
        [
            encoded_delta + expanded_delta,
            2 * encoded_delta + expanded_delta,
            2 * encoded_delta + 2 * expanded_delta,
        ],
    );

    for (token, expected) in [(narrow_spec, narrow_fuel), (wide_spec, wide_fuel)] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let sqlite = SqliteStore::open(&path).unwrap();
        seed(&sqlite, token);
        drop(sqlite);
        cold_replay(&path, expected);
    }
}
