//! The native projection reports observed paths over one quiescent writer view.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use std::collections::BTreeMap;

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        finalization_inventory::{
            local_references, Budget, DirectoryStep, FinalizationInventorySource, InventoryResult,
            LocalFact, LocalNode, PathEvidence, Projection, ProjectionProgress,
        },
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup,
        FINALIZATION_CELLS_FORMAT,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const COMPARTMENT: u64 = 1;
const NONE: Budget = Budget {
    record_operations: 0,
    logical_bytes: 0,
};
const SHORT: Budget = Budget {
    record_operations: 1,
    logical_bytes: 1,
};
const ADVANCE: Budget = Budget {
    record_operations: 1000,
    logical_bytes: 1 << 30,
};

const SEED: &str = r#"
    const registry = new FinalizationRegistry(() => {});
    const weak = new WeakMap();
    let root = {};
    let middle = {};
    let tail = {};
    let cycle = {};
    let independent = {};
    registry.register(root, undefined);
    registry.register(middle, undefined);
    registry.register(tail, undefined);
    registry.register(cycle, undefined);
    registry.register(independent, undefined);
    weak.set(root, middle);
    weak.set(middle, tail);
    weak.set(cycle, { back: cycle });
    middle = tail = cycle = undefined;
"#;
const DROP_ROOT: &str = "root = undefined;";
const ROLLBACK: &str = "root = independent = undefined; while (true) {}";

fn within<T>(step: &DirectoryStep<T>, budget: Budget) {
    assert!(step.work.record_operations <= budget.record_operations);
    assert!(step.work.logical_bytes <= budget.logical_bytes);
}

fn checked<T>(step: DirectoryStep<T>, budget: Budget) -> T {
    within(&step, budget);
    step.outcome.unwrap()
}

fn seed(group: &mut impl StoreGroup) {
    create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
    for source in [SEED, DROP_ROOT, ROLLBACK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
    run(group, SEED);
}

fn run(group: &mut impl StoreGroup, source: &str) {
    let progress = run_delivery(group, COMPARTMENT, source, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn publish(group: impl StoreGroup) {
    let result = group.commit(
        NextHead {
            revision: "seed".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn targets(source: &impl FinalizationInventorySource) -> Vec<LocalNode> {
    let mut registrations = BTreeMap::new();
    let mut after = None;
    loop {
        let step = source.next_point(after.as_ref(), ADVANCE);
        assert!(step.work.record_operations <= ADVANCE.record_operations);
        assert!(step.work.logical_bytes <= ADVANCE.logical_bytes);
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                if let Some(facts) = local_references(cursor.key(), &value).unwrap() {
                    for fact in facts {
                        if let LocalFact::Registration { cell, target, .. } = fact {
                            assert!(registrations.insert(cell, target).is_none());
                        }
                    }
                }
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture inventory exceeded its grant"),
        }
    }
    assert_eq!(registrations.len(), 5);
    registrations.into_values().collect()
}

fn paths(
    source: &impl FinalizationInventorySource,
    mut scan: Projection<'_>,
    expected: [bool; 5],
) -> Vec<LocalNode> {
    let targets = targets(source);
    assert!(matches!(
        checked(scan.witness(targets[0], NONE), NONE),
        PathEvidence::Deferred
    ));
    assert!(matches!(
        checked(scan.witness(targets[0], ADVANCE), ADVANCE),
        PathEvidence::Incomplete
    ));
    for budget in [NONE, SHORT] {
        assert!(matches!(
            checked(scan.advance(budget), budget),
            ProjectionProgress::Deferred
        ));
        assert!(matches!(
            checked(scan.witness(targets[0], ADVANCE), ADVANCE),
            PathEvidence::Incomplete
        ));
    }

    let mut complete = false;
    let mut advanced = false;
    for index in 0..20_000 {
        if index % 7 == 0 {
            for budget in [
                NONE,
                Budget {
                    record_operations: 1,
                    logical_bytes: 0,
                },
            ] {
                assert!(matches!(
                    checked(scan.advance(budget), budget),
                    ProjectionProgress::Deferred
                ));
            }
        }
        match checked(scan.advance(ADVANCE), ADVANCE) {
            ProjectionProgress::Deferred => panic!("fixture projection exceeded its grant"),
            ProjectionProgress::Complete => {
                complete = true;
                break;
            }
            ProjectionProgress::Inventory
            | ProjectionProgress::Checking
            | ProjectionProgress::Marking
            | ProjectionProgress::CheckingReferences => {
                advanced = true;
                assert!(matches!(
                    checked(scan.witness(targets[0], ADVANCE), ADVANCE),
                    PathEvidence::Incomplete
                ));
            }
        }
    }
    assert!(
        advanced && complete,
        "expected a bounded multi-step projection"
    );

    assert!(matches!(
        checked(scan.advance(ADVANCE), ADVANCE),
        ProjectionProgress::Complete
    ));
    for (&target, observed) in targets.iter().zip(expected) {
        assert!(matches!(
            checked(scan.witness(target, SHORT), SHORT),
            PathEvidence::Deferred
        ));
        let proof = checked(scan.witness(target, ADVANCE), ADVANCE);
        assert!(
            matches!(
                (proof, observed),
                (PathEvidence::Observed, true) | (PathEvidence::Unproven, false)
            ),
            "unexpected path evidence for {target:?}"
        );
    }
    let unmentioned =
        LocalNode::Object(pigiron::heap::ObjectId::from_bytes(u64::MAX.to_be_bytes()));
    assert!(matches!(
        checked(scan.witness(unmentioned, ADVANCE), ADVANCE),
        PathEvidence::Unproven
    ));
    targets
}

macro_rules! paths_in_writer {
    ($group:expr, $expected:expr) => {{
        let source = $group.finalization_inventory().unwrap();
        paths(&source, source.projection().unwrap(), $expected)
    }};
}

macro_rules! exercise {
    ($store:expr) => {{
        let store = $store;
        let before = [true, true, true, false, true];
        let after = [false, false, false, false, true];

        let mut group = store.begin(None).unwrap();
        seed(&mut group);
        let ids = paths_in_writer!(group, before);
        publish(group);

        let mut group = store.begin(Some("seed")).unwrap();
        let result = run_delivery(&mut group, COMPARTMENT, ROLLBACK, 512).unwrap();
        assert!(
            matches!(result, DeliveryProgress::FuelExhausted { .. }),
            "{result:?}"
        );
        assert_eq!(paths_in_writer!(group, before), ids);
        run(&mut group, DROP_ROOT);
        assert_eq!(paths_in_writer!(group, after), ids);
        group.discard().unwrap();

        let group = store.begin(Some("seed")).unwrap();
        assert_eq!(paths_in_writer!(group, before), ids);
        group.discard().unwrap();
    }};
}

#[test]
fn writer_projection_tracks_guarded_paths_and_discard_in_both_backends() {
    let fixture = cold::Fixture::new();
    exercise!(MemoryStore::new());
    exercise!(SqliteStore::open_finalization_cells(fixture.path()).unwrap());
}

fn unknown_point() -> PointKey {
    let key = PointKey {
        space: Space::Execution,
        key: b"\xffunknown-projection-role".to_vec(),
    };
    assert!(local_references(&key, &[1]).unwrap().is_none());
    key
}

fn assert_invalid(source: &impl FinalizationInventorySource, mut scan: Projection<'_>) {
    let targets = targets(source);
    for _ in 0..20_000 {
        let step = scan.advance(ADVANCE);
        within(&step, ADVANCE);
        match step.outcome {
            Err(_) => {
                let retry = scan.advance(ADVANCE);
                within(&retry, ADVANCE);
                assert!(retry.outcome.is_err());
                let witness = scan.witness(targets[0], ADVANCE);
                within(&witness, ADVANCE);
                assert!(!matches!(witness.outcome, Ok(PathEvidence::Observed)));
                return;
            }
            Ok(ProjectionProgress::Complete | ProjectionProgress::Deferred) => {
                panic!("invalid projection completed or deferred with a full grant");
            }
            Ok(_) => (),
        }
    }
    panic!("invalid projection did not reach the unknown point");
}

macro_rules! reject_unknown {
    ($store:expr) => {{
        let store = $store;
        let mut group = store.begin(None).unwrap();
        seed(&mut group);
        group.begin_delivery().unwrap();
        group
            .stage(&[Change::Put(unknown_point(), vec![1])], &[])
            .unwrap();
        assert!(group.finalization_inventory().is_err());
        group.finish_delivery().unwrap();
        let source = group.finalization_inventory().unwrap();
        assert_invalid(&source, source.projection().unwrap());
    }};
}

#[test]
fn unknown_execution_point_permanently_invalidates_both_projections() {
    let fixture = cold::Fixture::new();
    reject_unknown!(MemoryStore::new());
    reject_unknown!(SqliteStore::open_finalization_cells(fixture.path()).unwrap());
}
