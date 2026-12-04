use crate::{
    heap::finalization_cells::{allocation_key, cell_key, held_key},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

use super::*;

const LAST_COMMITTED: u64 = 96;

fn ordinal(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn seed(store: &SqliteStore) -> Head {
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let script = format!(
        "const owner = new FinalizationRegistry(() => {{}});
         for (let i = 0; i < {LAST_COMMITTED}; i++) {{
             owner.register(FinalizationRegistry, 42);
         }}"
    );
    let profile = ScriptProfile::FinalizationRegistry68;
    let artifact = compile_artifact_for_profile(&script, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, &script, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let publication = group.commit(
        NextHead {
            revision: "seed".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
    store.snapshot().unwrap().unwrap()
}

#[test]
fn staged_projection_sees_sealed_deliveries_and_skips_deleted_cells() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let store = SqliteStore::open_finalization_cells(&path).unwrap();
    let head = seed(&store);
    let observer = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
    let build_budget = FinalizationProjection::BUILD_ALLOWANCE;
    let seek_budget = FinalizationProjection::SEEK_ALLOWANCE;

    let source = group.verify_finalization_projection_source().unwrap();
    let mut original = source.start_projection().unwrap();
    assert_eq!(
        source.advance(&mut original, build_budget).outcome.unwrap(),
        ProjectionProgress::More
    );
    let (_, first) = source.next_registration(None).unwrap().unwrap();
    assert_eq!(first.cell, ordinal(1));
    let [frame, held]: [_; 2] = group
        .read(&[
            cell_key(first.owner, first.cell),
            held_key(first.owner, first.cell),
        ])
        .unwrap()
        .try_into()
        .unwrap();

    group.begin_delivery().unwrap();
    let next = ordinal(LAST_COMMITTED + 1);
    let mut changes = vec![
        Change::Put(allocation_key(), next.get().to_be_bytes().to_vec()),
        Change::Put(cell_key(first.owner, next), frame.unwrap()),
        Change::Put(held_key(first.owner, next), held.unwrap()),
    ];
    for cell in (2..LAST_COMMITTED).map(ordinal) {
        changes.push(Change::Delete(cell_key(first.owner, cell)));
        changes.push(Change::Delete(held_key(first.owner, cell)));
    }
    group.stage(&changes, &[]).unwrap();
    group.finish_delivery().unwrap();

    let old = cell_key(first.owner, ordinal(2));
    let new = cell_key(first.owner, next);
    let [old_committed, new_committed]: [_; 2] = observer
        .read(&head, &[old.clone(), new.clone()])
        .unwrap()
        .try_into()
        .unwrap();
    assert!(old_committed.is_some());
    assert!(new_committed.is_none());

    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Delete(held_key(first.owner, next))], &[])
        .unwrap();
    let before = store.work();
    assert_eq!(
        group
            .verify_finalization_projection_source()
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Stale
    );
    assert_eq!(store.work(), before);
    group.discard_delivery().unwrap();

    let source = group.verify_finalization_projection_source().unwrap();
    let before = store.work();
    assert_eq!(
        source
            .advance(&mut original, build_budget)
            .outcome
            .unwrap_err()
            .kind,
        StoreErrorKind::Stale
    );
    assert_eq!(store.work(), before);

    let mut projection = source.start_projection().unwrap();
    for _ in 0..3 {
        assert_eq!(
            source
                .advance(&mut projection, build_budget)
                .outcome
                .unwrap(),
            ProjectionProgress::More
        );
    }
    assert_eq!(
        source
            .advance(&mut projection, build_budget)
            .outcome
            .unwrap(),
        ProjectionProgress::Complete
    );
    let work = store.work();
    assert_eq!(work.read_records - before.read_records, 3);
    assert_eq!(work.fullscan_steps, before.fullscan_steps);

    let mut after = None;
    for expected in [1, LAST_COMMITTED, LAST_COMMITTED + 1] {
        let TargetProgress::Hit(row, cursor) = source
            .seek(&projection, &target, after.as_ref(), seek_budget)
            .outcome
            .unwrap()
        else {
            panic!("expected an active registration");
        };
        assert_eq!(row.owner, first.owner);
        assert_eq!(row.cell, ordinal(expected));
        after = Some(cursor);
    }
    assert!(matches!(
        source
            .seek(&projection, &target, after.as_ref(), seek_budget)
            .outcome
            .unwrap(),
        TargetProgress::Exhausted
    ));

    group.discard().unwrap();
    assert_eq!(
        observer.read(&head, &[old, new]).unwrap(),
        [old_committed, None]
    );
}

#[test]
fn staged_verification_rejects_wrong_format_closed_group_and_corrupt_image() {
    let fixture = layout_tests::Fixture::new();
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let group = store.begin(None).unwrap();
    let before = store.work();
    assert_eq!(
        group
            .verify_finalization_projection_source()
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    assert_eq!(store.work(), before);
    group.discard().unwrap();

    let head = seed(&store);
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let source = group.verify_finalization_projection_source().unwrap();
    let (_, first) = source.next_registration(None).unwrap().unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(&[Change::Delete(held_key(first.owner, first.cell))], &[])
        .unwrap();
    group.finish_delivery().unwrap();

    let error = group.verify_finalization_projection_source().err().unwrap();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(
        error
            .diagnostic
            .contains("missing or mismatched finalization held"),
        "{error}"
    );
    group.fail_group();
    let before = store.work();
    assert_eq!(
        group
            .verify_finalization_projection_source()
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Stale
    );
    assert_eq!(store.work(), before);
    store.verify_finalization_registration_image(&head).unwrap();
}
