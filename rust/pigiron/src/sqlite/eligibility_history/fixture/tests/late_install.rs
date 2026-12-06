use super::super::{
    next, next_owner, prepare_collection, Cell, CleanupIndex, CurrentIndex, Order, OwnerRange,
    SqliteGroup, WriterHistory,
};
use crate::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{eligibility_history::pending, layout_tests::Fixture, SqliteStore},
    store::{finalization_eligibility::collection_key, Change, Output, StoreErrorKind},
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

fn setup(group: &mut SqliteGroup<'_>) -> CleanupIndex {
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
    let mut index = CleanupIndex::current(group).unwrap();
    assert!(matches!(
        index.collect(group, CollectionInput, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        run_delivery(group, 1, RELEASE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    index
}

fn history_cells(group: &SqliteGroup<'_>) -> Vec<Cell> {
    let db = group.connection.as_ref().unwrap();
    let mut cells = Vec::new();
    let mut after = None;
    while let Some(cell) = next(db, after).unwrap() {
        assert_eq!(pending(db, cell.order.ordinal).unwrap(), Some(cell));
        cells.push(cell);
        after = Some(cell.order);
    }
    if let Some(first) = cells.first() {
        let mut range = OwnerRange {
            owner: first.owner,
            after: None,
            through: Order::end_of(cells.last().unwrap().order.clearing_input),
        };
        for &cell in &cells {
            assert_eq!(next_owner(db, range).unwrap(), Some(cell));
            range.after = Some(cell.order);
        }
        assert_eq!(next_owner(db, range).unwrap(), None);
    }
    cells
}

#[test]
fn late_high_fanout_install_failure_preserves_the_writer_for_exact_replay() {
    let control = Fixture::new();
    let control_store = SqliteStore::open_cleanup_trial(control.database()).unwrap();
    let mut reference = control_store.begin(None).unwrap();
    let mut reference_index = setup(&mut reference);

    let fixture = Fixture::new();
    let store = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    let mut index = setup(&mut group);

    let (exact, keys, expected) = {
        let inventory = reference.registration_inventory().unwrap();
        let history = WriterHistory(reference.connection.as_ref().unwrap());
        let (progress, edits) = prepare_collection(&inventory, &history, BUDGET).unwrap();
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
    assert_eq!(keys.last(), Some(&collection_key()));
    let prior_points = reference.read(&keys).unwrap();
    assert_eq!(
        prior_points.last().unwrap().as_deref(),
        Some(1_u64.to_be_bytes().as_slice())
    );
    let prior_history = history_cells(&reference);
    assert_eq!(prior_history.len(), 1);
    let prior_outputs = [7, 8].map(|byte| Output {
        tag: 69,
        payload: vec![byte],
    });
    assert_eq!(
        CleanupIndex::outputs(&mut reference).unwrap(),
        prior_outputs
    );
    assert_eq!(CleanupIndex::completed(&reference), 3);

    let reference_progress = reference_index
        .collect(&mut reference, CollectionInput, exact)
        .unwrap();
    assert!(matches!(
        reference_progress,
        DeliveryProgress::Quiescent { fuel } if fuel.consumed == exact && fuel.remaining == 0
    ));
    assert_eq!(reference.read(&keys).unwrap(), expected);
    let expected_history = history_cells(&reference);
    assert_eq!(expected_history.len(), FANOUT + 1);
    assert_eq!(CleanupIndex::completed(&reference), 4);
    assert_eq!(
        CleanupIndex::outputs(&mut reference).unwrap(),
        prior_outputs
    );
    reference.check_trial_points().unwrap();

    // Abort the clock update only after the full eligible fanout has reached
    // both the pending index and its change journal.
    group
        .connection
        .as_ref()
        .unwrap()
        .execute_batch(&format!(
            "CREATE TEMP TRIGGER reject_late_collection BEFORE UPDATE ON main.pigiron_gc_clock
             WHEN OLD.last = x'0000000000000001' AND NEW.last = x'0000000000000002'
              AND (SELECT count(*) FROM main.pigiron_gc_pending) = {total}
              AND (SELECT count(*) FROM temp.pigiron_gc_changed) = {total}
              AND NOT EXISTS (SELECT 1 FROM main.pigiron_gc_delta)
             BEGIN SELECT RAISE(ABORT, 'late collection clock failure'); END;",
            total = FANOUT + 1,
        ))
        .unwrap();

    let error = index
        .collect(&mut group, CollectionInput, exact)
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Storage);
    assert!(
        error.diagnostic.contains("late collection clock failure"),
        "{error}"
    );
    group
        .connection
        .as_ref()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_late_collection")
        .unwrap();

    assert_eq!(group.read(&keys).unwrap(), prior_points);
    assert_eq!(history_cells(&group), prior_history);
    assert_eq!(index.collection(&mut group).unwrap().unwrap().get(), 1);
    assert_eq!(CleanupIndex::completed(&group), 3);
    assert_eq!(CleanupIndex::outputs(&mut group).unwrap(), prior_outputs);
    group.check_trial_points().unwrap();

    assert_eq!(
        index.collect(&mut group, CollectionInput, exact).unwrap(),
        reference_progress
    );
    assert_eq!(group.read(&keys).unwrap(), expected);
    assert_eq!(history_cells(&group), expected_history);
    assert_eq!(index.collection(&mut group).unwrap().unwrap().get(), 2);
    assert_eq!(CleanupIndex::completed(&group), 4);
    assert_eq!(CleanupIndex::outputs(&mut group).unwrap(), prior_outputs);
    group.check_trial_points().unwrap();
    reference.discard().unwrap();
    group.discard().unwrap();
}
