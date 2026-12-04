//! Role-specific path counts from one exact, quiescent native writer view.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        finalization_inventory::{
            Budget, DirectoryStep, PathCounts, Projection, ProjectionProgress, WeakReferenceCounts,
        },
        MemoryStore, NextHead, Publication, Store, StoreGroup, FINALIZATION_CELLS_FORMAT,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const COMPARTMENT: u64 = 1;
const FANOUT: u64 = 257;
const DROP_ROOT: &str = "shared = undefined;";
const NONE: Budget = Budget {
    record_operations: 0,
    logical_bytes: 0,
};
const SHORT: Budget = Budget {
    record_operations: 1,
    logical_bytes: 1,
};
const LARGE: Budget = Budget {
    record_operations: 1000,
    logical_bytes: 1 << 30,
};

fn seed_script() -> String {
    format!(
        r#"
        let shared = {{}};
        let loose = {{}};
        const map = new WeakMap();
        let detachedMap = new WeakMap();
        map.set(shared, 7);
        map.set(loose, undefined);
        detachedMap.set(shared, loose);
        detachedMap.set(loose, 9);

        const set = new WeakSet();
        let detachedSet = new WeakSet();
        const stable = {{}};
        set.add(stable);
        set.add(shared);
        set.add(loose);
        detachedSet.add(shared);
        detachedSet.add(loose);

        const registry = new FinalizationRegistry(() => {{}});
        let detachedRegistry = new FinalizationRegistry(() => {{}});
        for (let index = 0; index < {FANOUT}; index++) {{
            registry.register(shared, index, shared);
        }}
        registry.register(loose, undefined, shared);
        registry.register(shared, undefined, loose);
        registry.register(shared, 5);
        detachedRegistry.register(shared, 1, shared);
        detachedRegistry.register(shared, 2, shared);
        detachedRegistry.register(shared, 3, shared);
        detachedRegistry.register(loose, 4, loose);
        loose = detachedMap = detachedSet = detachedRegistry = undefined;
    "#
    )
}

fn run(group: &mut impl StoreGroup, script: &str) {
    let result = run_delivery(group, COMPARTMENT, script, 2_000_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn seed(group: &mut impl StoreGroup) {
    let seed = seed_script();
    create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
    for script in [&seed, DROP_ROOT] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
    run(group, &seed);
}

fn publish(group: impl StoreGroup) {
    let result = group.commit(
        NextHead {
            revision: "weak-paths".into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn checked<T>(step: DirectoryStep<T>, budget: Budget) -> T {
    assert!(step.work.record_operations <= budget.record_operations);
    assert!(step.work.logical_bytes <= budget.logical_bytes);
    step.outcome.unwrap()
}

fn assert_counts(mut scan: Projection<'_>, shared_observed: bool) {
    assert!(!scan.verify_collection_edits().unwrap());
    let counted_shared = u64::from(shared_observed);
    let expected = WeakReferenceCounts {
        maps: PathCounts {
            total: 4,
            observed_owners: 2,
            observed_targets: 2 * counted_shared,
            observed_both: counted_shared,
        },
        sets: PathCounts {
            total: 5,
            observed_owners: 3,
            observed_targets: 1 + 2 * counted_shared,
            observed_both: 1 + counted_shared,
        },
        targets: PathCounts {
            total: FANOUT + 7,
            observed_owners: FANOUT + 3,
            observed_targets: (FANOUT + 5) * counted_shared,
            observed_both: (FANOUT + 2) * counted_shared,
        },
        tokens: PathCounts {
            total: FANOUT + 6,
            observed_owners: FANOUT + 2,
            observed_targets: (FANOUT + 4) * counted_shared,
            observed_both: (FANOUT + 1) * counted_shared,
        },
    };

    assert_eq!(checked(scan.weak_reference_counts(LARGE), LARGE), None);
    assert_eq!(
        checked(scan.advance(NONE), NONE),
        ProjectionProgress::Deferred
    );
    let mut reference_steps = 0;
    for index in 0..80_000 {
        if index % 17 == 0 {
            assert_eq!(
                checked(scan.advance(NONE), NONE),
                ProjectionProgress::Deferred
            );
            assert_eq!(checked(scan.weak_reference_counts(NONE), NONE), None);
        }
        let progress = checked(scan.advance(LARGE), LARGE);
        match progress {
            ProjectionProgress::Deferred => panic!("fixture exceeded its projection grant"),
            ProjectionProgress::CheckingReferences => {
                reference_steps += 1;
                assert_eq!(checked(scan.weak_reference_counts(LARGE), LARGE), None);
                if reference_steps == 1 {
                    assert!(!scan.verify_collection_edits().unwrap());
                    // The widest typed name here is the 33-byte artifact
                    // name. The first name check costs 1 + 2 * 33 + 64 bytes
                    // and one control plus three audit operations.
                    for budget in [
                        Budget {
                            record_operations: 3,
                            logical_bytes: 131,
                        },
                        Budget {
                            record_operations: 4,
                            logical_bytes: 130,
                        },
                    ] {
                        let short = scan.advance(budget);
                        assert_eq!(
                            (short.work.record_operations, short.work.logical_bytes),
                            (1, 1)
                        );
                        assert_eq!(checked(short, budget), ProjectionProgress::Deferred);
                    }
                    let exact = Budget {
                        record_operations: 4,
                        logical_bytes: 131,
                    };
                    let first_name = scan.advance(exact);
                    assert_eq!(
                        (
                            first_name.work.record_operations,
                            first_name.work.logical_bytes
                        ),
                        (4, 131)
                    );
                    assert_eq!(
                        checked(first_name, exact),
                        ProjectionProgress::CheckingReferences
                    );
                    reference_steps += 1;
                }
            }
            ProjectionProgress::Complete => {
                assert!(scan.verify_collection_edits().unwrap());
                let locators = expected.maps.total
                    + expected.sets.total
                    + expected.targets.total
                    + expected.tokens.total;
                assert!(
                    reference_steps >= locators,
                    "reference checking must step through each locator"
                );
                for budget in [
                    SHORT,
                    Budget {
                        record_operations: 1,
                        logical_bytes: 129,
                    },
                    Budget {
                        record_operations: 2,
                        logical_bytes: 128,
                    },
                ] {
                    let short = scan.weak_reference_counts(budget);
                    assert_eq!(
                        (short.work.record_operations, short.work.logical_bytes),
                        (1, 1)
                    );
                    assert_eq!(checked(short, budget), None);
                }
                let exact = Budget {
                    record_operations: 2,
                    logical_bytes: 129,
                };
                for budget in [exact, LARGE] {
                    let count = scan.weak_reference_counts(budget);
                    assert_eq!(
                        (count.work.record_operations, count.work.logical_bytes),
                        (2, 129)
                    );
                    assert_eq!(checked(count, budget), Some(expected));
                }
                return;
            }
            _ => assert_eq!(checked(scan.weak_reference_counts(LARGE), LARGE), None),
        }
    }
    panic!("fixture projection did not finish");
}

macro_rules! assert_writer_counts {
    ($group:expr, $root:expr) => {{
        let inventory = $group.finalization_inventory().unwrap();
        assert_counts(inventory.projection().unwrap(), $root);
    }};
}

macro_rules! exercise {
    ($store:expr) => {{
        let store = $store;
        let mut group = store.begin(None).unwrap();
        seed(&mut group);
        assert_writer_counts!(group, true);
        publish(group);

        let mut group = store.begin(Some("weak-paths")).unwrap();
        run(&mut group, DROP_ROOT);
        assert_writer_counts!(group, false);
        group.discard().unwrap();

        let group = store.begin(Some("weak-paths")).unwrap();
        assert_writer_counts!(group, true);
        group.discard().unwrap();
    }};
}

#[test]
fn role_counts_include_primitive_maps_aliased_tokens_and_high_fanout() {
    let fixture = cold::Fixture::new();
    exercise!(MemoryStore::new());
    exercise!(SqliteStore::open_finalization_cells(fixture.path()).unwrap());
}
