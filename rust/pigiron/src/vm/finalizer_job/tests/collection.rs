//! A consumer can collect again before dispatching any finalizers.
use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteGroup, SqliteStore},
    store::{
        finalization_eligibility::collection_key, finalization_inventory::CollectionMeasurement,
    },
    vm::{finalizer_job::run_attempt, CleanupDeliveryInput},
};

const SOURCE: &str = r#"
    globalThis.events = 'start;';
    globalThis.alias = { hits: 0 };
    globalThis.a = new FinalizationRegistry(held => {
        events += 'A;';
        held.hits++;
        out(new Uint8Array([2]));
    });
    globalThis.weak = new WeakMap();
    let gone = {};
    weak.set(gone, alias);
    a.register(gone, alias);
    gone = undefined;
    out(new Uint8Array([1]));
"#;

fn check(
    memory: &mut MemoryGroup<'_>,
    sqlite: &mut SqliteGroup<'_>,
    inputs: u64,
    ordinal: Option<u64>,
    ran: bool,
) {
    assert_eq!(memory.completed_inputs(), inputs);
    assert_eq!(CleanupIndex::completed(sqlite), inputs);
    let clock = [ordinal.map(|n| n.to_be_bytes().to_vec())];
    assert_eq!(memory.read(&[collection_key()]).unwrap(), clock);
    assert_eq!(sqlite.read(&[collection_key()]).unwrap(), clock);
    let (events, hits) = if ran { ("start;A;", 1) } else { ("start;", 0) };
    guest_state(memory, events, hits);
    guest_state(sqlite, events, hits);
    let outputs = memory.staged_outputs();
    assert_eq!(CleanupIndex::outputs(sqlite).unwrap(), outputs);
    assert_eq!(outputs.len(), if ran { 2 } else { 1 });
    for (output, byte) in outputs.iter().zip([1, 2]) {
        assert_eq!(output.tag, 69);
        assert_eq!(output.payload, [byte]);
    }
}

#[test]
fn exact_collection_preserves_earlier_outputs_and_only_cleanup_calls_the_guest() {
    let fixture = Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut memory = mem.begin(None).unwrap();
    let mut sqlite = sql.begin(None).unwrap();
    prepare(&mut memory, SOURCE);
    prepare(&mut sqlite, SOURCE);
    let mut a = Index::bind(&mut memory).unwrap();
    let mut b = CleanupIndex::bind(&mut sqlite).unwrap();
    let estimate = memory
        .finalization_inventory()
        .unwrap()
        .measure_collection(BUDGET)
        .unwrap();
    assert_eq!(
        estimate,
        sqlite
            .finalization_inventory()
            .unwrap()
            .measure_collection(BUDGET)
            .unwrap()
    );
    let CollectionMeasurement::Complete { fuel } = estimate else {
        panic!("{estimate:?}")
    };
    let exact = fuel.consumed;
    for budget in [0, exact - 1, exact] {
        let result = a.collect(&mut memory, CollectionInput, budget).unwrap();
        assert_eq!(
            result,
            b.collect(&mut sqlite, CollectionInput, budget).unwrap()
        );
        if budget < exact {
            assert!(matches!(result, DeliveryProgress::FuelExhausted { .. }));
            check(&mut memory, &mut sqlite, 1, None, false);
        } else {
            assert_eq!(quiescent(result), exact);
            check(&mut memory, &mut sqlite, 2, Some(1), false);
        }
    }
    let input = CleanupDeliveryInput { callback_limit: 1 };
    let callback_cost = {
        let control = MemoryStore::new();
        let mut writer = control.begin(None).unwrap();
        prepare(&mut writer, SOURCE);
        let mut index = clear(&mut writer);
        quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
        let cost = quiescent(cleanup(&mut writer, &mut index, 1, BUDGET));
        writer.discard().unwrap();
        cost
    };
    // Run the second GC before cleanup and the third after consumption.
    for (ordinal, inputs, ran, budget) in [(2, 3, false, callback_cost), (3, 5, true, 2)] {
        let gc = a.collect(&mut memory, CollectionInput, BUDGET).unwrap();
        assert_eq!(gc, b.collect(&mut sqlite, CollectionInput, BUDGET).unwrap());
        quiescent(gc);
        check(&mut memory, &mut sqlite, inputs, Some(ordinal), ran);
        let short = budget - 1;
        let failed = cleanup(&mut memory, &mut a, 1, short);
        assert_eq!(
            failed,
            run_attempt(&mut sqlite, &mut b, input, short).unwrap()
        );
        assert!(matches!(failed, DeliveryProgress::FuelExhausted { .. }));
        check(&mut memory, &mut sqlite, inputs, Some(ordinal), ran);
        let callbacks = cleanup(&mut memory, &mut a, 1, budget);
        assert_eq!(
            callbacks,
            run_attempt(&mut sqlite, &mut b, input, budget).unwrap()
        );
        assert_eq!(quiescent(callbacks), budget);
        check(&mut memory, &mut sqlite, inputs + 1, Some(ordinal), true);
    }
    memory.discard().unwrap();
    sqlite.discard().unwrap();
    drop(sql);
    assert!(mem.snapshot().unwrap().is_none());
    let reopened = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    assert!(reopened.snapshot().unwrap().is_none());
}
