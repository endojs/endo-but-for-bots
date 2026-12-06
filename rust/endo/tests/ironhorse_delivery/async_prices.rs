use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::Effect;
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;
use serde::Deserialize;

const FUNDED: u64 = 1_000_000_000;
const TAG: u32 = 7;

#[derive(Deserialize)]
struct Price {
    raw: u64,
    whole: u64,
    exact_budget: u64,
    one_short_budget: u64,
    expected_one_short_attempted_raw: u64,
    expected_one_short_attempted_whole: u64,
    expected_one_short_prior_raw: u64,
}

struct Case<'a> {
    setup: &'static str,
    scripts: &'a [(&'static str, &'static str)],
    value: u8,
    price: &'a Price,
}

impl Case<'_> {
    fn program(&self) -> Program {
        Program::compile(self.scripts, TAG).unwrap()
    }

    fn assert_short(&self, machine: &mut DeliveryMachine<impl HeapStore>) {
        let price = self.price;
        let error = machine
            .deliver(2, "input", price.one_short_budget)
            .unwrap_err();
        let Error::Fuel {
            attempted_raw,
            attempted_whole,
            last_settled_raw,
            remaining,
        } = error
        else {
            panic!("one short at {}: {error:?}", price.one_short_budget);
        };
        assert_eq!(attempted_raw, Some(price.expected_one_short_attempted_raw));
        assert_eq!(
            attempted_whole,
            Some(price.expected_one_short_attempted_whole)
        );
        assert_eq!(last_settled_raw, price.expected_one_short_prior_raw);
        assert_eq!(remaining, 0);
    }

    fn assert_exact(&self, machine: &mut DeliveryMachine<impl HeapStore>) {
        let price = self.price;
        assert_eq!(
            machine.deliver(2, "input", price.exact_budget).unwrap(),
            DeliveryReceipt {
                raw: price.raw,
                whole: price.whole,
                remaining: 0,
            }
        );
        assert_eq!(machine.usage().output_records, 0);
        assert_eq!(machine.usage().output_bytes, 0);
    }

    fn exercise<S: HeapStore>(&self, store: S, reopen: impl Fn(S) -> S) {
        let limits = Limits::default();
        let mut machine = DeliveryMachine::create(store, self.program(), limits, b"").unwrap();
        machine.deliver(1, self.setup, FUNDED).unwrap();
        machine.publish([1; 16], b"setup").unwrap();
        let seed = machine.committed().unwrap();
        assert_eq!(seed.frontier, 1);
        assert!(seed.pending.is_empty());

        self.assert_short(&mut machine);
        assert_eq!(machine.committed().unwrap(), seed);
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.usage().output_records, 0);
        assert!(matches!(
            machine.publish([2; 16], b"refused"),
            Err(Error::Rejected("empty group"))
        ));
        self.assert_exact(&mut machine);
        machine.abort().unwrap();
        assert_eq!(machine.committed().unwrap(), seed);

        let mut machine =
            DeliveryMachine::resume(reopen(machine.into_store()), self.program(), limits).unwrap();
        assert_eq!(machine.committed().unwrap(), seed);
        self.assert_short(&mut machine);
        assert_eq!(machine.committed().unwrap(), seed);
        assert_eq!(machine.usage().inputs, 0);

        self.assert_exact(&mut machine);

        // A failed next input reconstructs the successful input at its exact
        // budget from the published setup and the private journal prefix.
        let before = machine.usage();
        assert!(matches!(
            machine.deliver(3, "probe", 0),
            Err(Error::Fuel { .. })
        ));
        let replay = machine.usage();
        assert_eq!(replay.recovery_attempts, before.recovery_attempts + 1);
        assert_eq!(replay.replay_executions, before.replay_executions + 1);
        assert_eq!(
            replay.replay_raw,
            before.replay_raw + u128::from(self.price.raw)
        );
        assert_eq!(replay.inputs, 1);
        assert_eq!(replay.output_records, 0);
        assert_eq!(replay.output_bytes, 0);
        assert_eq!(machine.committed().unwrap(), seed);

        let effect = Effect {
            tag: TAG,
            bytes: vec![self.value],
        };
        machine.deliver(3, "probe", FUNDED).unwrap();
        machine.publish([3; 16], b"input and probe").unwrap();
        let published = machine.committed().unwrap();
        assert_eq!(published.frontier, 3);
        assert_eq!(published.transaction, b"input and probe");
        assert_eq!(published.pending.len(), 1);
        assert_eq!(published.pending[0].effects, std::slice::from_ref(&effect));

        let mut machine =
            DeliveryMachine::resume(reopen(machine.into_store()), self.program(), limits).unwrap();
        assert_eq!(machine.committed().unwrap(), published);
        machine.deliver(4, "probe", FUNDED).unwrap();
        machine.publish([4; 16], b"reopened probe").unwrap();
        let reopened = machine.committed().unwrap();
        assert_eq!(reopened.frontier, 4);
        assert_eq!(reopened.pending.len(), 2);
        assert_eq!(reopened.pending[0], published.pending[0]);
        assert_eq!(reopened.pending[1].effects, [effect]);
    }

    fn exercise_stores(&self) {
        self.exercise(MemoryStore::new(), |store| store);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("async.db");
        let profile = self.program().profile();
        let open = || SqliteHeapStore::open_publication(&path, profile).unwrap();
        self.exercise(open(), |store| {
            drop(store);
            open()
        });
    }
}

#[derive(Deserialize)]
struct NestedPrices {
    #[serde(rename = "false")]
    when_false: Price,
    #[serde(rename = "true")]
    when_true: Price,
}

#[test]
fn frozen_nested_promise_price_survives_replay_and_reopen() {
    const FALSE: &str = include_str!(
        "../../../engine/targets/native/fixtures/native-nested-reaction/setup-false.js"
    );
    const TRUE: &str = include_str!(
        "../../../engine/targets/native/fixtures/native-nested-reaction/setup-true.js"
    );
    const INPUT: &str =
        include_str!("../../../engine/targets/native/fixtures/native-nested-reaction/input.js");
    const EXPECTED: &str = include_str!(
        "../../../engine/targets/native/fixtures/native-nested-reaction/expected.json"
    );
    // Probe the source Promise separately to preserve the priced job path.
    const PROBE: &str = "p.then(value => { emit(new Uint8Array([value ? 1 : 0])); });";

    let prices: NestedPrices = serde_json::from_str(EXPECTED).unwrap();
    let scripts = [
        ("setup-false", FALSE),
        ("setup-true", TRUE),
        ("input", INPUT),
        ("probe", PROBE),
    ];
    for (setup, price, value) in [
        ("setup-false", &prices.when_false, 0),
        ("setup-true", &prices.when_true, 1),
    ] {
        Case {
            setup,
            scripts: &scripts,
            price,
            value,
        }
        .exercise_stores();
    }
}

#[test]
fn frozen_resumed_await_price_survives_replay_and_reopen() {
    const SETUP: &str =
        include_str!("../../../engine/targets/native/fixtures/native-resumed-await/setup.js");
    const INPUT: &str =
        include_str!("../../../engine/targets/native/fixtures/native-resumed-await/input.js");
    const PROBE: &str =
        include_str!("../../../engine/targets/native/fixtures/native-resumed-await/probe.js");
    const EXPECTED: &str =
        include_str!("../../../engine/targets/native/fixtures/native-resumed-await/expected.json");

    let price: Price = serde_json::from_str(EXPECTED).unwrap();
    Case {
        setup: "setup",
        scripts: &[("setup", SETUP), ("input", INPUT), ("probe", PROBE)],
        price: &price,
        value: 7,
    }
    .exercise_stores();
}
