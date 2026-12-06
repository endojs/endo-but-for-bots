use super::*;
use crate::store::{finalization_eligibility::collection_key, FINALIZATION_CLEANUP_FORMAT};
use crate::{
    compiler::ScriptProfile,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_eligibility::history::Removals,
        finalization_inventory::trace::prepare_collection,
    },
    vm::{provision_cleanup_trial, run_delivery, DeliveryProgress},
};

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        consumer: Vec::new(),
    }
}

fn stage_collection(group: &mut MemoryGroup<'_>, binding: &EligibilityBinding, ordinal: u64) {
    let clock = Change::Put(collection_key(), ordinal.to_be_bytes().to_vec());
    group.begin_trial_collection(binding).unwrap();
    group.stage_trial_collection(&clock).unwrap();
    let GroupEligibility { history, undo } = &mut *binding.borrow_mut();
    history
        .apply_collection_recording([Ok(clock)], undo)
        .unwrap();
    group.finish_delivery().unwrap();
}

fn trial_store() -> MemoryStore {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    let binding = group.bind_trial_eligibility().unwrap();
    stage_collection(&mut group, &binding, 1);
    assert!(matches!(
        group.commit_cleanup_trial(next("base"), &[]),
        Publication::Committed(_)
    ));
    store
}

fn assert_clock(group: &mut MemoryGroup<'_>, binding: &EligibilityBinding, clock: u64) {
    assert_eq!(
        binding
            .borrow()
            .history
            .collection()
            .map(|value| value.get()),
        Some(clock)
    );
    assert_eq!(
        group.read(&[collection_key()]).unwrap(),
        [Some(clock.to_be_bytes().to_vec())]
    );
}

#[test]
fn cleanup_trial_rejects_history_only_removal() {
    const SOURCE: &str =
        "const registry = new FinalizationRegistry(() => {}); registry.register({}, 1);";
    const BUDGET: u64 = 10_000_000;
    const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry69;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.select_cleanup_trial().unwrap();
    provision_cleanup_trial(&mut group, 1, &[]).unwrap();
    let code = compile_artifact_for_profile(SOURCE, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, SOURCE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let binding = group.current_trial_eligibility().unwrap();
    assert!(Rc::ptr_eq(
        &binding,
        &group.current_trial_eligibility().unwrap()
    ));
    {
        let GroupEligibility { history, undo } = &mut *binding.borrow_mut();
        let prepared = {
            let source = group.registration_inventory().unwrap();
            prepare_collection(&source, history, BUDGET)
                .unwrap()
                .1
                .unwrap()
        };
        group.begin_trial_collection(&binding).unwrap();
        history
            .apply_collection_recording(
                prepared.iter().map(|edit| {
                    let edit = edit?;
                    group.stage_trial_collection(&edit)?;
                    Ok(edit)
                }),
                undo,
            )
            .unwrap();
        group.finish_delivery().unwrap();
    }
    let pending = binding.borrow().history.next(None).unwrap();
    assert!(matches!(
        group.commit_cleanup_trial(next("base"), &[]),
        Publication::Committed(_)
    ));

    let mut group = store.begin(Some("base")).unwrap();
    let binding = group.current_trial_eligibility().unwrap();
    {
        let GroupEligibility { history, undo } = &mut *binding.borrow_mut();
        let mut removals = Removals::begin(history);
        removals.remove(pending).unwrap();
        removals.seal_into(undo);
    }
    assert!(matches!(
        group.commit_cleanup_trial(next("omitted"), &[]),
        Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt
    ));
    let mut reopened = store.begin(Some("base")).unwrap();
    let binding = reopened.current_trial_eligibility().unwrap();
    assert_eq!(binding.borrow().history.next(None), Some(pending));
}

#[test]
fn cleanup_trial_rolls_back_history_on_failed_publication() {
    let store = trial_store();
    for fault in [MemoryFault::Contention, MemoryFault::BeforePublication] {
        let mut group = store.begin(Some("base")).unwrap();
        assert_eq!(group.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
        let binding = group.bind_trial_eligibility().unwrap();
        assert_clock(&mut group, &binding, 1);
        stage_collection(&mut group, &binding, 2);
        store.inject_fault(fault);
        let publication = group.commit_cleanup_trial(next("failure"), &[]);
        match (fault, publication) {
            (MemoryFault::Contention, Publication::Contention(_))
            | (MemoryFault::BeforePublication, Publication::Failed(_)) => {}
            (_, publication) => panic!("unexpected publication: {publication:?}"),
        }
        assert_eq!(
            store.reconcile(Some("base"), "failure", true),
            Reconciliation::Unpublished
        );
    }

    let mut group = store.begin(Some("base")).unwrap();
    let binding = group.bind_trial_eligibility().unwrap();
    assert_clock(&mut group, &binding, 1);
    stage_collection(&mut group, &binding, 2);
    group.begin_delivery().unwrap();
    assert!(matches!(
        group.commit_cleanup_trial(next("active"), &[]),
        Publication::Conflict
    ));

    let mut group = store.begin(Some("base")).unwrap();
    let binding = group.bind_trial_eligibility().unwrap();
    assert_clock(&mut group, &binding, 1);
    stage_collection(&mut group, &binding, 2);
    group.fail_group();
    assert!(matches!(
        store.begin(Some("base")),
        Err(error) if error.kind == StoreErrorKind::Contention
    ));
    drop(group);
    let mut group = store.begin(Some("base")).unwrap();
    let binding = group.bind_trial_eligibility().unwrap();
    assert_clock(&mut group, &binding, 1);

    assert!(matches!(
        group.commit(next("ordinary"), &[]),
        Publication::Failed(error) if error.kind == StoreErrorKind::UnsupportedFormat
    ));

    let mut group = store.begin(Some("base")).unwrap();
    let binding = group.bind_trial_eligibility().unwrap();
    group
        .stage_group(&[Change::Put(collection_key(), 2_u64.to_be_bytes().to_vec())])
        .unwrap();
    assert!(matches!(
        group.commit_cleanup_trial(next("forged-clock"), &[]),
        Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt
    ));
    let mut group = store.begin(Some("base")).unwrap();
    let current = group.bind_trial_eligibility().unwrap();
    assert_clock(&mut group, &current, 1);
    assert!(group.check_trial_eligibility(&binding).is_err());
}

#[test]
fn cleanup_trial_reconciles_pending_and_acknowledged_state() {
    let store = trial_store();
    for (fault, publish, revision) in [
        (MemoryFault::PendingPublication, false, "discarded"),
        (MemoryFault::PendingPublication, true, "settled"),
        (MemoryFault::LostAcknowledgement, true, "lost"),
    ] {
        let base = store.snapshot().unwrap().unwrap();
        let mut group = store.begin(Some(&base.revision)).unwrap();
        let binding = group.bind_trial_eligibility().unwrap();
        let clock = binding.borrow().history.collection().unwrap().get();
        assert_clock(&mut group, &binding, clock);
        stage_collection(&mut group, &binding, clock + 1);
        group.begin_delivery().unwrap();
        group
            .stage(
                &[],
                &[Output {
                    tag: 7,
                    payload: vec![31],
                }],
            )
            .unwrap();
        group.finish_delivery().unwrap();
        store.inject_fault(fault);

        assert!(matches!(
            group.commit_cleanup_trial(next(revision), &[]),
            Publication::Indeterminate(_)
        ));
        assert_eq!(
            store.reconcile(Some(&base.revision), revision, false),
            Reconciliation::Unresolved
        );
        if fault == MemoryFault::PendingPublication {
            assert_eq!(
                store.reconcile(Some(&base.revision), revision, true),
                Reconciliation::Unresolved
            );
            assert!(matches!(
                store.begin(Some(&base.revision)),
                Err(error) if error.kind == StoreErrorKind::Contention
            ));
            assert_eq!(store.snapshot().unwrap().unwrap(), base);
            assert!(store.batch(&base, revision).unwrap().is_none());
            assert!(store.settle_pending(publish));
        } else {
            assert!(!store.settle_pending(publish));
        }
        let head = store.snapshot().unwrap().unwrap();
        let result = store.reconcile(Some(&base.revision), revision, true);
        if publish {
            assert_eq!(head.revision, revision);
            assert_eq!(head.frontier, add_frontier(&base.frontier, 2));
            assert!(matches!(result, Reconciliation::Committed(_)));
            assert_eq!(
                store.batch(&head, revision).unwrap().unwrap(),
                [OutboundRecord {
                    revision: revision.into(),
                    ordinal: 0,
                    tag: 7,
                    payload: vec![31],
                }]
            );
        } else {
            assert_eq!(head, base);
            assert!(matches!(result, Reconciliation::Unpublished));
            assert!(store.batch(&head, revision).unwrap().is_none());
        }
        let mut reopened = store.begin(Some(&head.revision)).unwrap();
        let current = reopened.bind_trial_eligibility().unwrap();
        assert_clock(&mut reopened, &current, clock + u64::from(publish));
        assert!(reopened.check_trial_eligibility(&binding).is_err());
    }
}
