use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;
use serde::Deserialize;

const FALSE: &str =
    include_str!("../../../engine/targets/native/fixtures/native-reaction-work/setup-false.js");
const TRUE: &str =
    include_str!("../../../engine/targets/native/fixtures/native-reaction-work/setup-true.js");
const INPUT: &str =
    include_str!("../../../engine/targets/native/fixtures/native-reaction-work/input.js");
const EXPECTED: &str =
    include_str!("../../../engine/targets/native/fixtures/native-reaction-work/expected.json");

#[derive(Deserialize)]
struct Prices {
    script_raw: u64,
    #[serde(rename = "false")]
    when_false: Arm,
    #[serde(rename = "true")]
    when_true: Arm,
}

#[derive(Deserialize)]
struct Arm {
    raw: u64,
    whole: u64,
    exact_budget: u64,
    one_short_budget: u64,
    expected_one_short_attempted_raw: u64,
    expected_one_short_attempted_whole: u64,
}

fn program() -> Program {
    Program::compile(&[("false", FALSE), ("true", TRUE), ("input", INPUT)], 7).unwrap()
}

fn assert_short(
    machine: &mut DeliveryMachine<impl HeapStore>,
    ordinal: u64,
    arm: &Arm,
    script_raw: u64,
) {
    let error = machine
        .deliver(ordinal, "input", arm.one_short_budget)
        .unwrap_err();
    let Error::Fuel {
        attempted_raw,
        attempted_whole,
        last_settled_raw,
        remaining,
    } = error
    else {
        panic!("input {ordinal} at {}: {error:?}", arm.one_short_budget);
    };
    assert_eq!(attempted_raw, Some(arm.expected_one_short_attempted_raw));
    assert_eq!(
        attempted_whole,
        Some(arm.expected_one_short_attempted_whole)
    );
    // The preceding settled check was at the start of the Promise drain.
    assert_eq!(last_settled_raw, script_raw);
    assert_eq!(remaining, 0);
}

fn exercise<S: HeapStore>(
    store: S,
    reopen: impl Fn(S) -> S,
    setup: &str,
    arm: &Arm,
    script_raw: u64,
) {
    let mut machine = DeliveryMachine::create(store, program(), Limits::default(), b"").unwrap();
    machine.deliver(1, setup, 1_000_000_000).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    let seed = machine.committed().unwrap();
    assert_eq!(seed.frontier, 1);
    assert_eq!(seed.transaction, b"seed");
    assert!(seed.pending.is_empty());

    assert_short(&mut machine, 2, arm, script_raw);
    assert_eq!(machine.committed().unwrap(), seed);
    assert_eq!(machine.usage().inputs, 0);

    let exact = DeliveryReceipt {
        raw: arm.raw,
        whole: arm.whole,
        remaining: 0,
    };
    assert_eq!(
        machine.deliver(2, "input", arm.exact_budget).unwrap(),
        exact
    );
    assert_eq!(machine.usage().output_records, 0);
    assert_eq!(machine.usage().output_bytes, 0);
    machine.abort().unwrap();

    let mut machine =
        DeliveryMachine::resume(reopen(machine.into_store()), program(), Limits::default())
            .unwrap();
    assert_eq!(machine.committed().unwrap(), seed);
    assert_short(&mut machine, 2, arm, script_raw);
    assert_eq!(machine.committed().unwrap(), seed);
    assert_eq!(
        machine.deliver(2, "input", arm.exact_budget).unwrap(),
        exact
    );

    // The same script leaves the seed Promise fulfilled with its original
    // result. Refusing the next input reconstructs the private ordinal 2.
    let before = machine.usage();
    assert_short(&mut machine, 3, arm, script_raw);
    assert_eq!(machine.committed().unwrap(), seed);
    let replay = machine.usage();
    assert_eq!(replay.recovery_attempts, before.recovery_attempts + 1);
    assert_eq!(replay.replay_executions, before.replay_executions + 1);
    assert_eq!(replay.replay_raw, before.replay_raw + u128::from(arm.raw));
    assert_eq!(replay.inputs, 1);
    assert_eq!(replay.output_records, 0);
    assert_eq!(replay.output_bytes, 0);

    machine.publish([2; 16], b"reaction").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 2);
    assert_eq!(published.transaction, b"reaction");
    assert!(published.pending.is_empty());
    let machine =
        DeliveryMachine::resume(reopen(machine.into_store()), program(), Limits::default())
            .unwrap();
    assert_eq!(machine.committed().unwrap(), published);
}

#[test]
fn frozen_promise_reaction_price_survives_replay_and_reopen() {
    let prices: Prices = serde_json::from_str(EXPECTED).unwrap();
    for (setup, arm) in [("false", &prices.when_false), ("true", &prices.when_true)] {
        exercise(
            MemoryStore::new(),
            |store| store,
            setup,
            arm,
            prices.script_raw,
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reaction.db");
        let open = || SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
        exercise(
            open(),
            |store| {
                drop(store);
                open()
            },
            setup,
            arm,
            prices.script_raw,
        );
    }
}
