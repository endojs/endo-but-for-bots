//! CLEANUP69-ROLLBACK-1 on a disposable writer transaction. Only the active
//! registration image is ever published. The projected GC remains private.
use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteStore},
    store::{
        finalization_eligibility::collection_key, NextHead, Publication, FINALIZATION_CELLS_FORMAT,
    },
    vm::{finalizer_job::run_attempt, CleanupDeliveryInput},
};

fn publish_active(mut group: impl StoreGroup) {
    prepare(&mut group, UNREGISTER);
    let result = group.commit(
        NextHead {
            revision: "base".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn watched(group: &mut impl StoreGroup) -> Vec<PointKey> {
    let a = owner(group, "a");
    let b = owner(group, "b");
    [(a, 1), (b, 2), (a, 3), (a, 4), (b, 5), (a, 6), (a, 7)]
        .into_iter()
        .flat_map(|(owner, cell)| pending_keys(owner, cell))
        .chain(mixed_token_keys(group, a, b))
        .chain([cells::allocation_key(), collection_key()])
        .collect()
}

#[test]
fn sqlite_callbacks_unregister_and_rollback_in_the_writer_savepoint() {
    let fixture = Fixture::new();
    let memory = MemoryStore::new();
    publish_active(memory.begin(None).unwrap());
    let (base, keys, active) = {
        let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        publish_active(sql.begin(None).unwrap());
        let base = sql.snapshot().unwrap().unwrap();
        let mut original = sql.begin(Some("base")).unwrap();
        let keys = watched(&mut original);
        let active = original.read(&keys).unwrap();
        original.discard().unwrap();
        (base, keys, active)
    };

    for callback_limit in [1, 3] {
        let exact = {
            let mut control = memory.begin(Some("base")).unwrap();
            let mut index = clear(&mut control);
            let spent = quiescent(cleanup(&mut control, &mut index, callback_limit, BUDGET));
            assert_mixed_cleanup(&mut control, &index, callback_limit == 3);
            control.discard().unwrap();
            spent
        };
        let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut writer = sql.begin(Some("base")).unwrap();
        let mut reference = memory.begin(Some("base")).unwrap();
        let mut mem_index = clear(&mut reference);
        let edits = projected_edits(
            &writer.finalization_inventory().unwrap(),
            directory_budget(256, 1 << 20).unwrap(),
        )
        .unwrap();
        let mut index = CleanupIndex::prepare(&mut writer, &edits).unwrap();
        let cleared = reference.read(&keys).unwrap();
        assert_ne!(cleared, active);
        assert_eq!(writer.read(&keys).unwrap(), cleared);
        let zero = CleanupDeliveryInput { callback_limit: 0 };
        assert_eq!(
            run_attempt(&mut writer, &mut index, zero, 0).unwrap(),
            DeliveryProgress::Rejected
        );
        assert_eq!(index.owner_seeks, 0);

        let input = CleanupDeliveryInput { callback_limit };
        let short = exact - 1;
        let failed = run_attempt(&mut writer, &mut index, input, short).unwrap();
        assert_eq!(
            failed,
            cleanup(&mut reference, &mut mem_index, callback_limit, short)
        );
        assert!(matches!(failed, DeliveryProgress::FuelExhausted { .. }));
        assert_eq!(writer.read(&keys).unwrap(), cleared);
        assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
        guest_state(&mut writer, "start;", 0);

        let prior_seeks = index.owner_seeks;
        let retry = run_attempt(&mut writer, &mut index, input, exact).unwrap();
        assert_eq!(
            retry,
            cleanup(&mut reference, &mut mem_index, callback_limit, exact)
        );
        assert_eq!(quiescent(retry), exact);
        assert_mixed_cleanup(&mut reference, &mem_index, callback_limit == 3);
        assert_eq!(index.owner_seeks - prior_seeks, mem_index.owner_seeks);
        assert_eq!(writer.read(&keys).unwrap(), reference.read(&keys).unwrap());
        assert_eq!(
            CleanupIndex::outputs(&mut writer).unwrap(),
            reference.staged_outputs()
        );

        // The other owner, any A registration left by a limit of one, then a
        // certified empty range. None of the removed registrations can recur.
        for _ in 0..3 {
            let max = CleanupDeliveryInput {
                callback_limit: u64::MAX,
            };
            let next = run_attempt(&mut writer, &mut index, max, BUDGET).unwrap();
            assert_eq!(
                next,
                cleanup(&mut reference, &mut mem_index, u64::MAX, BUDGET)
            );
            assert_eq!(writer.read(&keys).unwrap(), reference.read(&keys).unwrap());
            assert_eq!(
                CleanupIndex::outputs(&mut writer).unwrap(),
                reference.staged_outputs()
            );
        }
        let expected = if callback_limit == 1 {
            "start;A1;removed;absent;pRemoved;B1;A3;pA3;"
        } else {
            "start;A1;removed;absent;A3;pRemoved;pA3;B1;"
        };
        guest_state(&mut writer, expected, 2);
        reference.discard().unwrap();
        writer.discard().unwrap();
        drop(sql);
        let reopened = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        assert_eq!(reopened.snapshot().unwrap().as_ref(), Some(&base));
        assert_eq!(reopened.read(&base, &keys).unwrap(), active);
    }
}

// CLEANUP69-ROLLBACK-1. Exit without running any writer or connection destructors.
// This exercises loss of unpublished work, not recovery of a published successor.
#[test]
fn process_loss_before_publication_replays_the_same_callbacks() {
    const CHILD: &str = "PIGIRON_CLEANUP_BEFORE_PUBLICATION";
    fn replay(store: &SqliteStore, exit_early: bool) {
        let mut writer = store.begin(Some("base")).unwrap();
        guest_state(&mut writer, "start;", 0);
        let edits = projected_edits(
            &writer.finalization_inventory().unwrap(),
            directory_budget(256, 1 << 20).unwrap(),
        )
        .unwrap();
        let mut index = CleanupIndex::prepare(&mut writer, &edits).unwrap();
        let input = CleanupDeliveryInput { callback_limit: 3 };
        let result = run_attempt(&mut writer, &mut index, input, BUDGET).unwrap();
        let memory = MemoryStore::new();
        let mut reference = memory.begin(None).unwrap();
        prepare(&mut reference, UNREGISTER);
        let mut control = clear(&mut reference);
        assert_eq!(result, cleanup(&mut reference, &mut control, 3, BUDGET));
        assert_mixed_cleanup(&mut reference, &control, true);
        assert_eq!(
            CleanupIndex::outputs(&mut writer).unwrap(),
            reference.staged_outputs()
        );
        guest_state(&mut writer, "start;A1;removed;absent;A3;pRemoved;pA3;", 2);
        let keys = watched(&mut writer);
        assert_eq!(writer.read(&keys).unwrap(), reference.read(&keys).unwrap());
        reference.discard().unwrap();
        if exit_early {
            std::process::exit(71);
        }
        writer.discard().unwrap();
    }
    if let Some(path) = std::env::var_os(CHILD) {
        replay(&SqliteStore::open_finalization_cells(path).unwrap(), true);
        unreachable!();
    }
    let fixture = Fixture::new();
    let base = {
        let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        publish_active(store.begin(None).unwrap());
        store.snapshot().unwrap().unwrap()
    };
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "vm::finalizer_job::tests::unregister::sqlite::process_loss_before_publication_replays_the_same_callbacks", "--nocapture"])
        .env(CHILD, fixture.database())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(71), "{output:?}");
    let store = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    assert_eq!(store.snapshot().unwrap().as_ref(), Some(&base));
    assert_eq!(store.batch(&base, "base").unwrap(), None);
    assert_eq!(store.read(&base, &[collection_key()]).unwrap(), [None]);
    replay(&store, false);
}
