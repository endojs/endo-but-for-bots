//! CLEANUP69-INPUT-1. Exercise entry without a caller-supplied history.
use super::*;
use crate::{
    store::{finalization_eligibility::collection_key, FINALIZATION_CELLS_FORMAT},
    vm::{
        finalizer_job::native::{
            run_cleanup_delivery, run_collection, run_script_delivery, NativeWriter,
        },
        CleanupDeliveryInput,
    },
};

const ZERO: CleanupDeliveryInput = CleanupDeliveryInput { callback_limit: 0 };
const MAX: CleanupDeliveryInput = CleanupDeliveryInput {
    callback_limit: u64::MAX,
};

fn historical(mut group: impl NativeWriter) {
    prepare(&mut group, MIXED);
    for outcome in [
        run_collection(&mut group, CollectionInput, 0),
        run_cleanup_delivery(&mut group, ZERO, 0),
        run_cleanup_delivery(&mut group, MAX, BUDGET),
        run_script_delivery(&mut group, COMPARTMENT, MIXED, BUDGET),
    ] {
        assert_eq!(outcome.unwrap_err().kind, StoreErrorKind::UnsupportedFormat);
    }
    assert_eq!(group.read_bounded(&collection_key(), 8).unwrap(), None);
    // A diagnostic binding on 68 would prevent normal publication.
    let published = group.commit(
        NextHead {
            revision: "original".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
}

fn boundaries(group: &mut impl NativeWriter) {
    provision(group, MIXED, REMOVE);
    group.begin_delivery().unwrap();
    for outcome in [
        run_collection(group, CollectionInput, 0),
        run_cleanup_delivery(group, ZERO, 0),
        run_script_delivery(group, COMPARTMENT, MIXED, BUDGET),
    ] {
        assert_eq!(outcome.unwrap_err().kind, StoreErrorKind::Conflict);
    }
    group.discard_delivery().unwrap();
    quiescent(run_script_delivery(group, COMPARTMENT, MIXED, BUDGET).unwrap());
    assert_eq!(
        run_cleanup_delivery(group, ZERO, 0).unwrap(),
        DeliveryProgress::Rejected
    );
    for outcome in [
        run_collection(group, CollectionInput, 0),
        run_cleanup_delivery(group, MAX, 0),
    ] {
        assert!(
            matches!(outcome.unwrap(), DeliveryProgress::FuelExhausted { fuel }
            if fuel.consumed == 0 && fuel.remaining == 0)
        );
    }
    assert_eq!(quiescent(run_cleanup_delivery(group, MAX, 2).unwrap()), 2);
    assert_eq!(group.read_bounded(&collection_key(), 8).unwrap(), None);
    quiescent(run_collection(group, CollectionInput, BUDGET).unwrap());
    quiescent(run_script_delivery(group, COMPARTMENT, REMOVE, BUDGET).unwrap());
    quiescent(run_cleanup_delivery(group, MAX, BUDGET).unwrap());
    assert_eq!(
        group.read_bounded(&collection_key(), 8).unwrap(),
        Some(1u64.to_be_bytes().to_vec())
    );
}

fn original_head(store: &impl Store) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "1");
    let effects = store.batch(&head, "original").unwrap().unwrap();
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].payload, [0]);
}

#[test]
fn memory_checks_tuple_before_binding_and_reuses_history_for_scripts() {
    let original = MemoryStore::new();
    historical(original.begin(None).unwrap());
    original_head(&original);
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    boundaries(&mut group);
    assert_eq!(group.completed_inputs(), 5);
    check_outputs(&group, &[0, 7, 9, 4]);
    group.check_trial_points().unwrap();
}

#[cfg(feature = "native-sqlite")]
#[test]
fn sqlite_checks_tuple_before_binding_and_reuses_history_for_scripts() {
    use crate::sqlite::{layout_tests::Fixture, CleanupIndex, SqliteStore};
    let old = Fixture::new();
    let original = SqliteStore::open_finalization_cells(old.database()).unwrap();
    historical(original.begin(None).unwrap());
    original_head(&original);
    let fixture = Fixture::new();
    let store = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    boundaries(&mut group);
    assert_eq!(CleanupIndex::completed(&group), 5);
    let outputs = CleanupIndex::outputs(&mut group).unwrap();
    assert_eq!(outputs.len(), 4);
    for (output, expected) in outputs.iter().zip([0, 7, 9, 4]) {
        assert_eq!(output.payload, [expected]);
    }
    group.check_trial_points().unwrap();
}

// Compare the SQLite read counters at the framing boundary. An invalid
// callback body of the right width must stay unread until the full debit.
#[cfg(feature = "native-sqlite")]
#[test]
fn callback_framing_reads_only_the_length_before_the_payload_debit() {
    use crate::{
        heap::finalization_cells as cells,
        sqlite::{layout_tests::Fixture, SqliteStore},
    };
    let fixture = Fixture::new();
    let store = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    provision(&mut group, MIXED, REMOVE);
    quiescent(run_script_delivery(&mut group, COMPARTMENT, MIXED, BUDGET).unwrap());
    quiescent(run_collection(&mut group, CollectionInput, BUDGET).unwrap());
    let (key, mut state) = rows(&group.registration_inventory().unwrap())
        .into_iter()
        .find(|(key, _)| {
            key.space == crate::store::Space::Heap && key.key.first() == Some(&cells::OWNER_STATE)
        })
        .unwrap();
    let (_, callback) = cells::decode_owner_state(&state).unwrap();
    let width = u64::try_from(callback.len()).unwrap();
    state[0] = 0xff;
    group
        .stage_group(&[Change::Put(key.clone(), state.clone())])
        .unwrap();

    let mut attempt = |budget| {
        let before = store.work();
        let result = run_cleanup_delivery(&mut group, MAX, budget);
        let after = store.work();
        assert_eq!(after.fullscan_steps, before.fullscan_steps);
        (result, after.read_bytes - before.read_bytes)
    };
    // Input and vat seek fit, callback framing does not.
    let (before, admission) = attempt(2);
    assert!(
        matches!(before.unwrap(), DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == 2)
    );
    let (short, framed) = attempt(3 + width - 1);
    assert!(
        matches!(short.unwrap(), DeliveryProgress::FuelExhausted { fuel }
        if fuel.consumed == 3 && fuel.remaining == width - 1)
    );
    let address = 1 + key.key.len() as u64;
    assert_eq!(framed - admission, address);
    let (paid, read) = attempt(3 + width);
    assert_eq!(paid.unwrap_err().kind, StoreErrorKind::Corrupt);
    assert_eq!(read - framed, address + state.len() as u64);
    assert!(group.registration_inventory().is_err());
    group.discard().unwrap();
    assert!(store.snapshot().unwrap().is_none());
}

fn inconsistent_clock(group: &mut impl NativeWriter, collect: bool) {
    provision(group, MIXED, REMOVE);
    quiescent(run_script_delivery(group, COMPARTMENT, MIXED, BUDGET).unwrap());
    quiescent(run_collection(group, CollectionInput, BUDGET).unwrap());
    group
        .stage_group(&[Change::Put(collection_key(), 2u64.to_be_bytes().to_vec())])
        .unwrap();
    let result = if collect {
        run_collection(group, CollectionInput, BUDGET)
    } else {
        run_cleanup_delivery(group, MAX, BUDGET)
    };
    let error = result.unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("position"), "{error:?}");
}

#[test]
fn mismatched_history_invalidates_the_writer_at_either_entry() {
    let store = MemoryStore::new();
    for collect in [true, false] {
        let mut group = store.begin(None).unwrap();
        group.select_cleanup_trial().unwrap();
        inconsistent_clock(&mut group, collect);
        assert!(group.registration_inventory().is_err());
        group.discard().unwrap();
        assert!(store.snapshot().unwrap().is_none());
    }
    #[cfg(feature = "native-sqlite")]
    {
        use crate::sqlite::{layout_tests::Fixture, SqliteStore};
        let fixture = Fixture::new();
        let sql = SqliteStore::open_cleanup_trial(fixture.database()).unwrap();
        for collect in [true, false] {
            let mut group = sql.begin(None).unwrap();
            group.select_cleanup_trial().unwrap();
            inconsistent_clock(&mut group, collect);
            assert!(group.registration_inventory().is_err());
            group.discard().unwrap();
            assert!(sql.snapshot().unwrap().is_none());
        }
    }
}
