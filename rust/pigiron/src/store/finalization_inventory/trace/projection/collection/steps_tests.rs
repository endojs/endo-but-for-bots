use super::{key, Preparation, Progress, Projection};
use crate::{
    compiler::ScriptProfile,
    heap::finalization_cells::{self as cells, CellFrame, ACTIVE_CELL, TOKEN_INDEX},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_eligibility::{collection_key, history::History},
        finalization_inventory::{directory_budget, fuel::Fuel, InventoryReader},
        gc_queries::Budget,
        Change, MemoryStore, Store, StoreGroup,
    },
    vm::{provision_cleanup_trial, run_delivery, DeliveryProgress},
};

const FANOUT: usize = 64;
const FUEL: u64 = 1_000_000;

fn seed(group: &mut impl StoreGroup) {
    provision_cleanup_trial(group, 1, &[]).unwrap();
    let mut script = String::from(
        "const registry = new FinalizationRegistry(() => {});
         const map = new WeakMap();
         const set = new WeakSet();
         let target = {};
         const retained = {};
         registry.register(retained, 8, {});
         map.set(target, 0);
         set.add(target);",
    );
    for _ in 0..FANOUT {
        script.push_str("registry.register(target, 7, target);");
    }
    script.push_str("target = undefined; const unrelated = { '");
    script.push_str(&"x".repeat(96));
    script.push_str("': 0 };");
    let profile = ScriptProfile::FinalizationRegistry69;
    let code = compile_artifact_for_profile(&script, profile).unwrap();
    install_for_profile(group, 1, &code, profile).unwrap();
    assert!(matches!(
        run_delivery(group, 1, &script, FUEL).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

#[derive(Debug, Eq, PartialEq)]
struct Transcript {
    edits: Vec<Change>,
    fuel: u64,
    steps: Vec<(Budget, u64)>,
    debits: Vec<u64>,
}

fn transcript(source: &impl InventoryReader, history: &History, exact: bool) -> Transcript {
    let fuel = Fuel::recording(FUEL);
    fuel.unit().unwrap(); // Admitted input, before the first inventory successor.
    let scan = Projection::with_fuel(source, fuel.clone(), Some(history)).unwrap();
    let scan = super::super::finish_scan(scan, directory_budget(256, 1 << 20).unwrap()).unwrap();
    let initial = fuel.remaining();
    if exact {
        let mut unfinished = Preparation::new(&scan).unwrap();
        let step = unfinished.advance(Budget::default());
        assert!(matches!(step.outcome.unwrap(), Progress::Deferred));
        assert!(unfinished.finish().is_err());
        assert_eq!(fuel.remaining(), initial);
    }
    let mut cursor = Preparation::new(&scan).unwrap();
    let mut steps = Vec::new();
    for _ in 0..10_000 {
        let grant = cursor.grant().unwrap();
        let remaining = fuel.remaining();
        let budget = if exact {
            assert!(grant.record_operations > 0 && grant.logical_bytes > 0);
            for short in [
                Budget {
                    record_operations: grant.record_operations - 1,
                    ..grant
                },
                Budget {
                    logical_bytes: grant.logical_bytes - 1,
                    ..grant
                },
            ] {
                let step = cursor.advance(short);
                assert!(matches!(step.outcome.unwrap(), Progress::Deferred));
                assert!(step.work.record_operations <= short.record_operations);
                assert!(step.work.logical_bytes <= short.logical_bytes);
                assert_eq!(fuel.remaining(), remaining);
                assert_eq!(cursor.grant().unwrap(), grant);
            }
            grant
        } else {
            Budget {
                record_operations: grant.record_operations + 1024,
                logical_bytes: grant.logical_bytes + 4096,
            }
        };
        let step = cursor.advance(budget);
        assert!(step.work.record_operations <= grant.record_operations);
        assert!(step.work.logical_bytes <= grant.logical_bytes);
        steps.push((step.work, remaining - fuel.remaining()));
        match step.outcome.unwrap() {
            Progress::Deferred => panic!("the advancing grant deferred"),
            Progress::Advanced => {}
            Progress::Complete => {
                let edits = cursor
                    .finish()
                    .unwrap()
                    .iter()
                    .collect::<Result<_, _>>()
                    .unwrap();
                assert!(!fuel.exhausted());
                return Transcript {
                    edits,
                    fuel: initial - fuel.remaining(),
                    steps,
                    debits: fuel.debits(),
                };
            }
        }
    }
    panic!("collection preparation did not terminate");
}

fn check(source: &impl InventoryReader, history: &History) -> Transcript {
    let exact = transcript(source, history, true);
    let larger = transcript(source, history, false);
    assert_eq!(exact, larger);
    assert!(exact.steps.len() > FANOUT);

    // The actual driver adapts its inventory grants. Compare each debit
    // with the independently driven projection and post-mark steps above.
    let total = exact.debits.iter().sum::<u64>();
    for budget in [total, total - 1] {
        let fuel = Fuel::recording(budget);
        let (measurement, edits) =
            super::super::measurement::prepare(source, Some(history), fuel.clone(), |_, _| {})
                .unwrap();
        use crate::store::finalization_inventory::CollectionMeasurement;
        if budget == total {
            assert!(matches!(
                measurement,
                CollectionMeasurement::Complete { .. }
            ));
            assert_eq!(fuel.debits(), exact.debits);
            let edits = edits
                .unwrap()
                .iter()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(edits, exact.edits);
        } else {
            assert!(matches!(
                measurement,
                CollectionMeasurement::FuelExhausted { .. }
            ));
            assert!(edits.is_none());
            assert_eq!(fuel.debits(), exact.debits[..exact.debits.len() - 1]);
        }
        assert_eq!(fuel.remaining(), 0);
    }

    // Fail on the final charged successor after the preceding edits have
    // reached scratch. No second advance can recover or expose those edits.
    let fuel = Fuel::new(FUEL);
    let scan = Projection::with_fuel(source, fuel.clone(), Some(history)).unwrap();
    let scan = super::super::finish_scan(scan, directory_budget(256, 1 << 20).unwrap()).unwrap();
    fuel.payload(fuel.remaining() - (exact.fuel - 1)).unwrap();
    let mut cursor = Preparation::new(&scan).unwrap();
    let last_debit = exact
        .steps
        .iter()
        .rposition(|(_, debit)| *debit > 0)
        .unwrap();
    for (index, &(grant, debit)) in exact.steps[..=last_debit].iter().enumerate() {
        let before = fuel.remaining();
        let step = cursor.advance(grant);
        assert_eq!(step.work, grant);
        if index == last_debit {
            assert_eq!(debit, 1);
            assert!(step.outcome.is_err());
            assert!(fuel.exhausted());
            assert_eq!(fuel.remaining(), 0);
            assert!(cursor.grant().is_err());
            assert!(cursor.advance(grant).outcome.is_err());
        } else {
            assert!(matches!(step.outcome, Ok(Progress::Advanced)));
            assert_eq!(before - fuel.remaining(), debit);
        }
    }
    assert!(cursor.finish().is_err());
    exact
}

fn scenario<G: StoreGroup>(
    group: &mut G,
    inspect: impl Fn(&G, &History) -> Transcript,
) -> [Transcript; 2] {
    seed(group);
    let mut history = History::default();
    let first = inspect(group, &history);
    // One clock, three weak membership/value removals, one target
    // clearing per registration, and two edits to strip a dead token
    // from the registration whose target remains reachable.
    assert_eq!(first.edits.len(), 1 + 3 + 4 * FANOUT + 2);
    assert!(first
        .edits
        .windows(2)
        .all(|pair| key(&pair[0]) < key(&pair[1])));
    let active: Vec<_> = first
        .edits
        .iter()
        .filter_map(|change| match change {
            Change::Put(key, body) if key.key.first() == Some(&ACTIVE_CELL) => {
                CellFrame::decode(body).ok().map(|frame| (key, frame))
            }
            _ => None,
        })
        .collect();
    let [(active_key, frame)] = active.as_slice() else {
        panic!("expected exactly one edit to an active registration");
    };
    assert!(frame.token.is_none());
    let (owner, ordinal) = cells::decode_cell_key(&active_key.key, ACTIVE_CELL).unwrap();
    assert!(first.edits.iter().any(|change| match change {
        Change::Delete(key) if key.key.first() == Some(&TOKEN_INDEX) => {
            let (candidate_owner, _, candidate_ordinal) =
                cells::decode_token_index_key(&key.key).unwrap();
            (candidate_owner, candidate_ordinal) == (owner, ordinal)
        }
        _ => false,
    }));
    assert_eq!(group.read(&[collection_key()]).unwrap(), [None]);
    history
        .apply_collection(first.edits.iter().cloned())
        .unwrap();
    assert_eq!(
        std::iter::successors(history.next(None), |cell| history.next(Some(cell.order))).count(),
        FANOUT
    );
    group.stage_group(&first.edits).unwrap();
    let second = inspect(group, &history);
    assert_eq!(
        second.edits,
        [Change::Put(collection_key(), 2u64.to_be_bytes().to_vec())]
    );
    assert_eq!(
        group.read(&[collection_key()]).unwrap(),
        [Some(1u64.to_be_bytes().to_vec())]
    );
    [first, second]
}

fn memory_scenario() -> [Transcript; 2] {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    let result = scenario(&mut group, |group, history| {
        check(&group.registration_inventory().unwrap(), history)
    });
    group.discard().unwrap();
    result
}

#[test]
fn grants_bound_high_fanout_and_prior_eligibility_preparation() {
    memory_scenario();
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_preparation_matches_memory_edits_and_fuel() {
    use crate::sqlite::{layout_tests::Fixture, SqliteStore};

    let fixture = Fixture::new();
    let store = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    let sqlite = scenario(&mut group, |group, history| {
        check(&group.registration_inventory().unwrap(), history)
    });
    group.discard().unwrap();
    let memory = memory_scenario();
    for (sqlite, memory) in sqlite.iter().zip(&memory) {
        assert_eq!(sqlite.edits, memory.edits);
        assert_eq!(sqlite.fuel, memory.fuel);
        assert_eq!(sqlite.debits, memory.debits);
    }
}
