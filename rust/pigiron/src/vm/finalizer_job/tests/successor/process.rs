//! CLEANUP69-FUEL-1 and CLEANUP69-ROLLBACK-1 on durable native trial heads.
use super::*;
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteGroup, SqliteStore},
    store::{
        finalization_eligibility::collection_key, Checkpoint, OutboundRecord, Output,
        Reconciliation,
    },
    vm::{
        finalizer_job::{run_attempt, run_script},
        CleanupDeliveryInput,
    },
};
use std::{env, path::Path, process};

const DATABASE: &str = "PIGIRON_CLEANUP69_RECOVERY_DATABASE";
const MODE: &str = "PIGIRON_CLEANUP69_RECOVERY_MODE";
const FUEL: &str = "PIGIRON_CLEANUP69_RECOVERY_FUEL";
const BASE: &str = "base";
const ATTEMPT: &str = "cleanup";
const SEED: &str = r#"
    let target = {};
    const registry = new FinalizationRegistry(() => {
        out(new Uint8Array([1]));
        Promise.resolve().then(() => out(new Uint8Array([2])));
    });
    registry.register(target, 0);
"#;
const UNROOT: &str = "target = undefined;";
const CALL: CleanupDeliveryInput = CleanupDeliveryInput { callback_limit: 1 };

fn publish(writer: SqliteGroup<'_>, revision: &str) {
    let result = writer.commit_cleanup_trial(
        NextHead {
            revision: revision.into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn clear_target(writer: &mut SqliteGroup<'_>) -> CleanupIndex {
    assert_eq!(writer.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
    assert!(!writer.supports_consumer_message_delivery());
    let mut index = CleanupIndex::bind(writer).unwrap();
    quiescent(run_script(writer, &mut index, COMPARTMENT, UNROOT, BUDGET).unwrap());
    quiescent(index.collect(writer, CollectionInput, BUDGET).unwrap());
    assert_eq!(CleanupIndex::completed(writer), 2);
    assert!(CleanupIndex::outputs(writer).unwrap().is_empty());
    writer.check_trial_points().unwrap();
    index
}

fn outputs() -> [Output; 2] {
    [1, 2].map(|byte| Output {
        tag: 69,
        payload: vec![byte],
    })
}

fn replay(store: &SqliteStore, exact: u64) -> SqliteGroup<'_> {
    let mut writer = store.begin(Some(BASE)).unwrap();
    let mut index = clear_target(&mut writer);
    let eligible = rows(&writer.registration_inventory().unwrap());
    let short = exact - 1;
    let exhausted = run_attempt(&mut writer, &mut index, CALL, short).unwrap();
    assert!(
        matches!(exhausted, DeliveryProgress::FuelExhausted { fuel }
            if fuel.initial == short && fuel.schedule == PROFILE_69.schedule()),
        "{exhausted:?}"
    );
    assert_eq!(rows(&writer.registration_inventory().unwrap()), eligible);
    assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
    assert_eq!(CleanupIndex::completed(&writer), 2);
    writer.check_trial_points().unwrap();

    assert_eq!(
        quiescent(run_attempt(&mut writer, &mut index, CALL, exact).unwrap()),
        exact
    );
    assert_eq!(CleanupIndex::outputs(&mut writer).unwrap(), outputs());
    assert_eq!(CleanupIndex::completed(&writer), 3);
    writer.check_trial_points().unwrap();
    writer
}

fn child(path: &Path, mode: &str, exact: u64, code: i32) {
    let output = process::Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "vm::finalizer_job::tests::successor::process::precommit_loss_replays_and_postcommit_loss_recovers_the_batch",
            "--nocapture",
        ])
        .env(DATABASE, path)
        .env(MODE, mode)
        .env(FUEL, exact.to_string())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{mode}: {output:?}");
}

#[test]
fn precommit_loss_replays_and_postcommit_loss_recovers_the_batch() {
    if let Some(path) = env::var_os(DATABASE) {
        let store = SqliteStore::open_cleanup_trial(path).unwrap();
        let writer = replay(&store, env::var(FUEL).unwrap().parse().unwrap());
        match env::var(MODE).unwrap().as_str() {
            "precommit" => process::exit(71),
            "postcommit" => {
                publish(writer, ATTEMPT);
                // Leave the embedding without an acknowledgement after SQLite COMMIT.
                process::exit(72);
            }
            mode => panic!("unexpected recovery mode: {mode}"),
        }
    }

    let fixture = Fixture::new();
    let path = fixture.database();
    let (base, active, exact) = {
        let store = SqliteStore::open_cleanup_trial(&path).unwrap();
        let mut seed = store.begin(None).unwrap();
        seed.select_cleanup_trial().unwrap();
        setup(&mut seed, SEED, UNROOT);
        CleanupIndex::bind(&mut seed).unwrap();
        let active = rows(&seed.registration_inventory().unwrap());
        publish(seed, BASE);
        let base = store.snapshot().unwrap().unwrap();
        assert_eq!(base.frontier, "1");
        assert_eq!(base.format_version, FINALIZATION_CLEANUP_FORMAT);
        let mut control = store.begin(Some(BASE)).unwrap();
        let mut index = clear_target(&mut control);
        let exact = quiescent(run_attempt(&mut control, &mut index, CALL, BUDGET).unwrap());
        assert_eq!(CleanupIndex::outputs(&mut control).unwrap(), outputs());
        control.discard().unwrap();
        (base, active, exact)
    };

    child(&path, "precommit", exact, 71);
    {
        let store = SqliteStore::open_cleanup_trial(&path).unwrap();
        assert_eq!(
            store.reconcile(Some(BASE), ATTEMPT, true),
            Reconciliation::Unpublished
        );
        assert_eq!(store.snapshot().unwrap().as_ref(), Some(&base));
        assert_eq!(store.batch(&base, ATTEMPT).unwrap(), None);
        assert_eq!(store.read(&base, &[collection_key()]).unwrap(), [None]);
        let mut writer = store.begin(Some(BASE)).unwrap();
        CleanupIndex::bind(&mut writer).unwrap();
        assert_eq!(rows(&writer.registration_inventory().unwrap()), active);
        assert_eq!(CleanupIndex::completed(&writer), 0);
        assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
        writer.discard().unwrap();
    }

    child(&path, "postcommit", exact, 72);
    let store = SqliteStore::open_cleanup_trial(&path).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(
        store.reconcile(Some(BASE), ATTEMPT, true),
        Reconciliation::Committed(Checkpoint {
            revision: ATTEMPT.into(),
            format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        })
    );
    assert_eq!(head.frontier, "4");
    assert_eq!(head.format_version, FINALIZATION_CLEANUP_FORMAT);
    let expected = [0, 1].map(|ordinal| OutboundRecord {
        revision: ATTEMPT.into(),
        ordinal,
        tag: 69,
        payload: vec![ordinal as u8 + 1],
    });
    assert_eq!(store.batch(&head, ATTEMPT).unwrap().unwrap(), expected);

    let mut writer = store.begin(Some(ATTEMPT)).unwrap();
    let mut index = CleanupIndex::bind(&mut writer).unwrap();
    assert_eq!(
        quiescent(run_attempt(&mut writer, &mut index, CALL, BUDGET).unwrap()),
        2
    );
    assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
    publish(writer, "next");
    let next = store.snapshot().unwrap().unwrap();
    assert_eq!(next.frontier, "5");
    assert_eq!(store.batch(&next, "next").unwrap(), None);
    assert_eq!(store.batch(&next, ATTEMPT).unwrap().unwrap(), expected);
}

#[test]
fn published_collection_restores_pending_cells_for_unregister_and_cleanup() {
    let fixture = Fixture::new();
    let path = fixture.database();
    let (collected, eligible) = {
        let store = SqliteStore::open_cleanup_trial(&path).unwrap();
        let mut seed = store.begin(None).unwrap();
        seed.select_cleanup_trial().unwrap();
        setup(&mut seed, MIXED, REMOVE);
        CleanupIndex::bind(&mut seed).unwrap();
        publish(seed, BASE);
        let mut writer = store.begin(Some(BASE)).unwrap();
        let mut index = CleanupIndex::bind(&mut writer).unwrap();
        quiescent(index.collect(&mut writer, CollectionInput, BUDGET).unwrap());
        assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
        let eligible = rows(&writer.registration_inventory().unwrap());
        publish(writer, "collected");
        (store.snapshot().unwrap().unwrap(), eligible)
    };
    assert_eq!(collected.frontier, "2");

    let store = SqliteStore::open_cleanup_trial(path).unwrap();
    assert_eq!(store.snapshot().unwrap().as_ref(), Some(&collected));
    assert_eq!(store.batch(&collected, "collected").unwrap(), None);
    for commit in [false, true] {
        let mut writer = store.begin(Some("collected")).unwrap();
        assert_eq!(rows(&writer.registration_inventory().unwrap()), eligible);
        let mut index = CleanupIndex::bind(&mut writer).unwrap();
        quiescent(run_script(&mut writer, &mut index, COMPARTMENT, REMOVE, BUDGET).unwrap());
        quiescent(run_attempt(&mut writer, &mut index, CALL, BUDGET).unwrap());
        assert_eq!(
            CleanupIndex::outputs(&mut writer).unwrap(),
            [7, 9, 4].map(|byte| Output {
                tag: 69,
                payload: vec![byte],
            })
        );
        writer.check_trial_points().unwrap();
        if commit {
            publish(writer, ATTEMPT);
        } else {
            writer.discard().unwrap();
            assert_eq!(store.snapshot().unwrap().as_ref(), Some(&collected));
        }
    }

    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "4");
    let batch = store.batch(&head, ATTEMPT).unwrap().unwrap();
    assert_eq!(
        batch
            .into_iter()
            .map(|record| record.payload)
            .collect::<Vec<_>>(),
        [vec![7], vec![9], vec![4]]
    );
}
