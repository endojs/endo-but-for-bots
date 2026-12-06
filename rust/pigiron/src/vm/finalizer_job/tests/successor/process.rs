//! CLEANUP69-FUEL-1 and CLEANUP69-ROLLBACK-1 on durable native heads.
use super::*;
#[cfg(not(feature = "native-finalization"))]
use crate::vm::finalizer_job::native::{run_cleanup_delivery, run_collection, run_script_delivery};
#[cfg(feature = "native-finalization")]
use crate::vm::{run_cleanup_delivery, run_collection, run_delivery as run_script_delivery};
use crate::{
    sqlite::{layout_tests::Fixture, CleanupIndex, SqliteGroup, SqliteStore},
    store::{
        finalization_eligibility::collection_key, Checkpoint, OutboundRecord, Output,
        Reconciliation,
    },
    vm::CleanupDeliveryInput,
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

// Run the same process-loss assertions through the public API when enabled
// and through the diagnostic writer in a queries-only build.
fn open_store(path: impl AsRef<Path>) -> Result<SqliteStore, crate::store::StoreError> {
    #[cfg(feature = "native-finalization")]
    return SqliteStore::open_finalization_registry(path);
    #[cfg(not(feature = "native-finalization"))]
    SqliteStore::open_cleanup_trial(path)
}

fn publish(writer: SqliteGroup<'_>, revision: &str) {
    let head = NextHead {
        revision: revision.into(),
        format_version: FINALIZATION_CLEANUP_FORMAT.into(),
        consumer: vec![],
    };
    #[cfg(feature = "native-finalization")]
    let result = writer.commit(head, &[]);
    #[cfg(not(feature = "native-finalization"))]
    let result = writer.commit_cleanup_trial(head, &[]);
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed_trial(writer: &mut SqliteGroup<'_>, create: &str, edit: &str) {
    #[cfg(not(feature = "native-finalization"))]
    {
        writer.select_cleanup_trial().unwrap();
        provision(writer, create, edit);
    }
    #[cfg(feature = "native-finalization")]
    {
        crate::vm::create_finalization_registry_compartment(
            writer,
            COMPARTMENT,
            &[Endowment {
                name: "out".into(),
                tag: 69,
            }],
        )
        .unwrap();
        for source in [create, edit] {
            let code = compile_artifact_for_profile(source, PROFILE_69).unwrap();
            install_for_profile(writer, COMPARTMENT, &code, PROFILE_69).unwrap();
        }
    }
    let progress = run_script_delivery(writer, COMPARTMENT, create, BUDGET).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == PROFILE_69.schedule()),
        "{progress:?}"
    );
}

fn clear_target(writer: &mut SqliteGroup<'_>) {
    assert_eq!(writer.checkpoint_format(), FINALIZATION_CLEANUP_FORMAT);
    assert!(!writer.supports_consumer_message_delivery());
    quiescent(run_script_delivery(writer, COMPARTMENT, UNROOT, BUDGET).unwrap());
    quiescent(run_collection(writer, CollectionInput, BUDGET).unwrap());
    assert_eq!(CleanupIndex::completed(writer), 2);
    assert!(CleanupIndex::outputs(writer).unwrap().is_empty());
    writer.check_trial_points().unwrap();
}

fn outputs() -> [Output; 2] {
    [1, 2].map(|byte| Output {
        tag: 69,
        payload: vec![byte],
    })
}

fn replay(store: &SqliteStore, exact: u64) -> SqliteGroup<'_> {
    let mut writer = store.begin(Some(BASE)).unwrap();
    clear_target(&mut writer);
    let eligible = rows(&writer.registration_inventory().unwrap());
    let short = exact - 1;
    let exhausted = run_cleanup_delivery(&mut writer, CALL, short).unwrap();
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
        quiescent(run_cleanup_delivery(&mut writer, CALL, exact).unwrap()),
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
        let store = open_store(path).unwrap();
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
        let store = open_store(&path).unwrap();
        let mut seed = store.begin(None).unwrap();
        seed_trial(&mut seed, SEED, UNROOT);
        let active = rows(&seed.registration_inventory().unwrap());
        publish(seed, BASE);
        let base = store.snapshot().unwrap().unwrap();
        assert_eq!(base.frontier, "1");
        assert_eq!(base.format_version, FINALIZATION_CLEANUP_FORMAT);
        let mut control = store.begin(Some(BASE)).unwrap();
        clear_target(&mut control);
        let exact = quiescent(run_cleanup_delivery(&mut control, CALL, BUDGET).unwrap());
        assert_eq!(CleanupIndex::outputs(&mut control).unwrap(), outputs());
        control.discard().unwrap();
        (base, active, exact)
    };

    child(&path, "precommit", exact, 71);
    {
        let store = open_store(&path).unwrap();
        assert_eq!(
            store.reconcile(Some(BASE), ATTEMPT, true),
            Reconciliation::Unpublished
        );
        assert_eq!(store.snapshot().unwrap().as_ref(), Some(&base));
        assert_eq!(store.batch(&base, ATTEMPT).unwrap(), None);
        assert_eq!(store.read(&base, &[collection_key()]).unwrap(), [None]);
        let mut writer = store.begin(Some(BASE)).unwrap();
        assert_eq!(rows(&writer.registration_inventory().unwrap()), active);
        assert_eq!(CleanupIndex::completed(&writer), 0);
        assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
        writer.discard().unwrap();
    }

    child(&path, "postcommit", exact, 72);
    let store = open_store(&path).unwrap();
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
    assert_eq!(
        quiescent(run_cleanup_delivery(&mut writer, CALL, BUDGET).unwrap()),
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
        let store = open_store(&path).unwrap();
        let mut seed = store.begin(None).unwrap();
        seed_trial(&mut seed, MIXED, REMOVE);
        publish(seed, BASE);
        let mut writer = store.begin(Some(BASE)).unwrap();
        quiescent(run_collection(&mut writer, CollectionInput, BUDGET).unwrap());
        assert!(CleanupIndex::outputs(&mut writer).unwrap().is_empty());
        let eligible = rows(&writer.registration_inventory().unwrap());
        publish(writer, "collected");
        (store.snapshot().unwrap().unwrap(), eligible)
    };
    assert_eq!(collected.frontier, "2");

    let store = open_store(path).unwrap();
    assert_eq!(store.snapshot().unwrap().as_ref(), Some(&collected));
    assert_eq!(store.batch(&collected, "collected").unwrap(), None);
    for commit in [false, true] {
        let mut writer = store.begin(Some("collected")).unwrap();
        assert_eq!(rows(&writer.registration_inventory().unwrap()), eligible);
        quiescent(run_script_delivery(&mut writer, COMPARTMENT, REMOVE, BUDGET).unwrap());
        quiescent(run_cleanup_delivery(&mut writer, CALL, BUDGET).unwrap());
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
