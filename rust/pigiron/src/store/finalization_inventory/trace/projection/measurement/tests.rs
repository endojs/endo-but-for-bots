mod width;

use super::*;
use crate::{
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_eligibility::collection_key,
        finalization_inventory::{FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreGroup,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

const SOURCE: &str = r#"
    const token = {};
    const registry = new FinalizationRegistry(held => { throw held; });
    let target = {};
    const retained = {};
    const map = new WeakMap();
    const live = new WeakSet();
    const packed = new Set([1, 2, 3, 4]);
    map.set(retained, token);
    live.add(target);
    registry.register(target, { retained }, token);
    registry.register(retained, { id: 2 });
    target = undefined;
"#;

fn seed(group: &mut impl StoreGroup) {
    let profile = ScriptProfile::FinalizationRegistry68;
    create_finalization_cells_compartment(group, 1, &[]).unwrap();
    let code = compile_artifact_for_profile(SOURCE, profile).unwrap();
    install_for_profile(group, 1, &code, profile).unwrap();
    let result = run_delivery(group, 1, SOURCE, 1_000_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn exhausted(result: CollectionMeasurement, budget: u64, spent: u64) {
    assert_eq!(
        result,
        CollectionMeasurement::FuelExhausted {
            fuel: FuelAccounting {
                schedule: "pigiron-script-work-69",
                initial: budget,
                consumed: spent,
                remaining: budget - spent,
            }
        }
    );
}

fn transcript(reader: &impl InventoryReader) -> (Vec<(ProjectionProgress, u64)>, u64) {
    let mut steps = Vec::new();
    let result = measure(reader, None, u64::MAX, |phase, spent| {
        steps.push((phase, spent))
    })
    .unwrap();
    let CollectionMeasurement::Complete { fuel } = result else {
        panic!("{result:?}")
    };
    assert_eq!(fuel.remaining, u64::MAX - fuel.consumed);
    assert_eq!(fuel.schedule, "pigiron-script-work-69");
    (steps, fuel.consumed)
}

#[test]
fn payload_refusal_never_spends_a_partial_width_and_replay_keeps_the_writer_unchanged() {
    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    seed(&mut group);
    let source = group.finalization_inventory().unwrap();
    let (steps, exact) = transcript(&source);
    let mut cursor = None;
    let (before_payload, width) = steps
        .iter()
        .find_map(|&(phase, spent)| {
            assert_eq!(phase, ProjectionProgress::Inventory);
            let next = source.next_point(cursor.as_ref(), directory_budget(256, 1 << 20).unwrap());
            let InventoryResult::Point {
                value,
                cursor: next,
            } = next.outcome.unwrap()
            else {
                panic!("missing multi-byte inventory record")
            };
            cursor = Some(next);
            // One successor before the all-or-nothing payload debit.
            (value.len() > 1).then_some((spent + 1, value.len() as u64))
        })
        .unwrap();
    let exact_payload = before_payload + width;
    for (budget, spent) in [
        (0, 0),
        (1, 1),
        (exact_payload - 1, before_payload),
        (exact_payload, exact_payload),
    ] {
        exhausted(source.measure_collection(budget).unwrap(), budget, spent);
    }
    for phase in [
        ProjectionProgress::Checking,
        ProjectionProgress::Marking,
        ProjectionProgress::Complete,
    ] {
        let start = steps.iter().find(|(p, _)| *p == phase).unwrap().1;
        exhausted(source.measure_collection(start).unwrap(), start, start);
    }
    exhausted(
        source.measure_collection(exact - 1).unwrap(),
        exact - 1,
        exact - 1,
    );
    assert!(matches!(source.measure_collection(exact).unwrap(),
        CollectionMeasurement::Complete { fuel } if fuel.consumed == exact && fuel.remaining == 0));
    assert_eq!(group.read(&[collection_key()]).unwrap(), [None]);
    assert!(group.staged_outputs().is_empty());
    group.discard().unwrap();
}

#[cfg(feature = "native-sqlite")]
#[test]
fn cold_sqlite_and_memory_charge_identical_steps_and_preserve_the_committed_base() {
    use crate::{
        sqlite::{layout_tests::Fixture, SqliteStore},
        store::{NextHead, Publication, FINALIZATION_CELLS_FORMAT},
    };
    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    seed(&mut group);
    let a = group.finalization_inventory().unwrap();
    let (steps, exact) = transcript(&a);
    let fixture = Fixture::new();
    let base = {
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut writer = store.begin(None).unwrap();
        seed(&mut writer);
        let staged = writer.finalization_inventory().unwrap();
        assert_eq!(transcript(&staged), (steps.clone(), exact));
        assert!(matches!(
            writer.commit(
                NextHead {
                    revision: "base".into(),
                    format_version: FINALIZATION_CELLS_FORMAT.into(),
                    consumer: vec![]
                },
                &[]
            ),
            Publication::Committed(_)
        ));
        store.snapshot().unwrap().unwrap()
    };
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let writer = store.begin(Some("base")).unwrap();
    let b = writer.finalization_inventory().unwrap();
    assert_eq!(transcript(&b), (steps.clone(), exact));
    let mut budgets = vec![0, 1, 3, exact - 1, exact];
    for phase in [
        ProjectionProgress::Checking,
        ProjectionProgress::Marking,
        ProjectionProgress::Complete,
    ] {
        let start = steps.iter().find(|(p, _)| *p == phase).unwrap().1;
        budgets.extend([start, start + 1]);
    }
    for budget in budgets {
        assert_eq!(
            a.measure_collection(budget).unwrap(),
            b.measure_collection(budget).unwrap(),
            "budget {budget}"
        );
    }
    writer.discard().unwrap();
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(base));
}

#[test]
fn cached_code_pays_the_same_probe_and_atomic_width_as_cold_code() {
    use super::super::{super::cached_code, Reads};
    use crate::store::finalization_inventory::DirectoryProgress;

    let memory = MemoryStore::new();
    let mut group = memory.begin(None).unwrap();
    seed(&mut group);
    let source = group.finalization_inventory().unwrap();
    let mut directory = source.open_directory().unwrap();
    let grant = directory_budget(256, 1 << 20).unwrap();
    while let DirectoryProgress::Point { .. } = directory.advance(grant).outcome.unwrap() {}
    let code = compile_artifact_for_profile(SOURCE, ScriptProfile::FinalizationRegistry68).unwrap();
    let width = code.bytes().len() as u64;
    // Two complete reads, then a third probe with one byte missing.
    let cost = 1 + width;
    let fuel = Fuel::new(3 * cost - 1);
    directory.set_fuel(fuel.clone());
    let reads = Reads {
        max_key: 256,
        max_value: 1 << 20,
        fuel: fuel.clone(),
        ..Reads::default()
    };
    reads.remaining.set(1);
    let mut cache = None;
    for remaining in [2 * cost - 1, cost - 1] {
        cached_code(&mut cache, &directory, &reads, code.identity()).unwrap();
        assert_eq!(fuel.remaining(), remaining);
        assert_eq!(reads.remaining.get(), 0);
    }
    assert!(cached_code(&mut cache, &directory, &reads, code.identity()).is_err());
    assert!(fuel.exhausted());
    assert_eq!(fuel.remaining(), width - 1);
}

#[test]
fn inventory_grants_grow_only_in_bytes_and_stop_at_the_counter_limit() {
    let mut grant = initial_inventory_grant().unwrap();
    let first = grant;
    for _ in 0..u64::BITS {
        if grant.logical_bytes == u64::MAX {
            break;
        }
        let next = wider(grant).unwrap();
        assert_eq!(next.record_operations, first.record_operations);
        assert!(next.logical_bytes > grant.logical_bytes);
        grant = next;
    }
    assert_eq!(grant.logical_bytes, u64::MAX);
    assert!(wider(grant).is_err());
}
