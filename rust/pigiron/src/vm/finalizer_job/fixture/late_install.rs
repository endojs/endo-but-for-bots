use super::{prepare_collection, Cell, GroupEligibility, Index, MemoryGroup, Order, OwnerRange};
use crate::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        finalization_eligibility::collection_key, Change, MemoryStore, Output, PointKey, Store,
        StoreErrorKind, StoreGroup,
    },
    vm::{provision_cleanup_trial, run_delivery, CollectionInput, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
const BUDGET: u64 = 10_000_000;
const FANOUT: usize = 40;
const CREATE: &str = r#"
    globalThis.target = {};
    globalThis.registry = new FinalizationRegistry(() => {});
    registry.register({}, 0);
    for (let i = 0; i < 40; i++) {
        registry.register(target, i + 1);
    }
    out(new Uint8Array([7]));
"#;
const RELEASE: &str = "target = undefined; out(new Uint8Array([8]));";

fn setup(group: &mut MemoryGroup<'_>) -> Index {
    group.select_cleanup_trial().unwrap();
    provision_cleanup_trial(
        group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 69,
        }],
    )
    .unwrap();
    for source in [CREATE, RELEASE] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(group, 1, CREATE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { fuel } if fuel.schedule == PROFILE.schedule()
    ));
    let mut index = Index::current(group).unwrap();
    assert!(matches!(
        index.collect(group, CollectionInput, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        index.script(group, 1, RELEASE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    index
}

fn history_cells(index: &Index) -> (Vec<Cell>, Vec<Cell>) {
    let state = index.binding.borrow();
    let GroupEligibility { history, undo } = &*state;
    let mut cells = Vec::new();
    let mut after = None;
    while let Some(cell) = history.next(after) {
        assert_eq!(history.pending(cell.order.ordinal), Some(cell));
        cells.push(cell);
        after = Some(cell.order);
    }
    if let Some(first) = cells.first() {
        let mut range = OwnerRange {
            owner: first.owner,
            after: None,
            through: Order::end_of(history.collection().unwrap()),
        };
        for &cell in &cells {
            assert_eq!(history.next_owner(range), Some(cell));
            range.after = Some(cell.order);
        }
        assert_eq!(history.next_owner(range), None);
    }
    (cells, undo.changed_cells(history).collect())
}

#[test]
fn late_high_fanout_install_failure_preserves_the_writer_for_exact_replay() {
    let control = MemoryStore::new();
    let mut reference = control.begin(None).unwrap();
    let mut reference_index = setup(&mut reference);
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let mut index = setup(&mut group);

    let (exact, keys, expected): (u64, Vec<PointKey>, Vec<Option<Vec<u8>>>) = {
        let state = reference_index.binding.borrow();
        let inventory = reference.registration_inventory().unwrap();
        let (progress, edits) = prepare_collection(&inventory, &state.history, BUDGET).unwrap();
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("expected a complete collection: {progress:?}");
        };
        let (keys, expected): (Vec<_>, Vec<_>) = edits
            .unwrap()
            .iter()
            .map(|edit| match edit.unwrap() {
                Change::Put(key, bytes) => (key, Some(bytes)),
                Change::Delete(key) => (key, None),
            })
            .unzip();
        (fuel.consumed, keys, expected)
    };
    let clock = collection_key();
    assert_eq!(keys.last(), Some(&clock));
    assert!(keys.len() > FANOUT);
    let prior_points = reference.read(&keys).unwrap();
    assert_eq!(
        prior_points.last().unwrap().as_deref(),
        Some(1_u64.to_be_bytes().as_slice())
    );
    let prior_history = history_cells(&reference_index);
    assert_eq!(prior_history.0.len(), 1);
    assert_eq!(prior_history.0, prior_history.1);
    let prior_outputs = [
        Output {
            tag: 69,
            payload: vec![7],
        },
        Output {
            tag: 69,
            payload: vec![8],
        },
    ];
    assert_eq!(reference.staged_outputs(), prior_outputs);
    assert_eq!(reference.completed_inputs(), 3);

    let reference_progress = reference_index
        .collect(&mut reference, CollectionInput, exact)
        .unwrap();
    assert!(matches!(
        reference_progress,
        DeliveryProgress::Quiescent { fuel } if fuel.consumed == exact && fuel.remaining == 0
    ));
    assert_eq!(reference.read(&keys).unwrap(), expected);
    let next_history = history_cells(&reference_index);
    assert_eq!(next_history.0.len(), FANOUT + 1);
    assert_eq!(next_history.0, next_history.1);
    assert_eq!(reference.staged_outputs(), prior_outputs);
    assert_eq!(reference.completed_inputs(), 4);

    store.inject_stage_write_fault_at(clock);
    let error = index
        .collect(&mut group, CollectionInput, exact)
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Storage);
    assert_eq!(group.read(&keys).unwrap(), prior_points);
    assert_eq!(history_cells(&index), prior_history);
    assert_eq!(
        index.binding.borrow().history.collection().unwrap().get(),
        1
    );
    assert_eq!(group.completed_inputs(), 3);
    assert_eq!(group.staged_outputs(), prior_outputs);
    group.check_trial_points().unwrap();

    assert_eq!(
        index.collect(&mut group, CollectionInput, exact).unwrap(),
        reference_progress
    );
    assert_eq!(group.read(&keys).unwrap(), expected);
    assert_eq!(history_cells(&index), next_history);
    assert_eq!(
        index.binding.borrow().history.collection().unwrap().get(),
        2
    );
    assert_eq!(group.completed_inputs(), 4);
    assert_eq!(group.staged_outputs(), prior_outputs);
    group.check_trial_points().unwrap();
}
