//! End-to-end grant, restart and stale-head controls for one projection quantum.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::{
    sqlite::{
        positive::{Binding, Meter, Phase, PositiveProjection, StepError},
        InventoryBudget, InventorySourceId, SqliteStore,
    },
    store::{NextHead, Publication, StoreErrorKind},
};
use std::{fs, path::Path};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

fn meter() -> Meter {
    Meter::new(InventoryBudget {
        record_operations: 192,
        logical_bytes: 1024 * 1024,
    })
}

fn seeded() -> (cold::Fixture, SqliteStore, Binding) {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/support/bigint-operators58/profile58-consumer.sqlite"),
        &path,
    )
    .unwrap();
    let source = SqliteStore::open(&path).unwrap();
    let binding = Binding {
        generation: [0x17; 32],
        path,
        source: InventorySourceId([0x58; 32]),
        head: source.snapshot().unwrap().unwrap(),
    };
    (fixture, source, binding)
}

#[test]
fn complete_quantum_or_preserve_position_at_a_reopened_genuine_head() {
    let (_fixture, source, binding) = seeded();
    let scratch = cold::Fixture::new();
    let mut projection =
        PositiveProjection::initialize(&scratch.path(), &binding, &source, &mut meter()).unwrap();
    let prior = projection.position(&binding, &mut meter()).unwrap();
    assert_eq!(prior.phase, Phase::Inventory);
    let control = cold::Fixture::new();
    let control_binding = Binding {
        generation: [0x18; 32],
        ..binding.clone()
    };
    let mut probe =
        PositiveProjection::initialize(&control.path(), &control_binding, &source, &mut meter())
            .unwrap();
    for _ in 0..3 {
        let mut measured = meter();
        let expected = probe
            .step(&source, &control_binding, &mut measured)
            .unwrap();
        let used = measured.work();
        let prior = projection.position(&binding, &mut meter()).unwrap();
        for (operations, bytes) in [
            (used.record_operations - 1, used.logical_bytes),
            (used.record_operations, used.logical_bytes - 1),
            (0, used.logical_bytes),
            (used.record_operations, 0),
        ] {
            let mut short = Meter::new(InventoryBudget {
                record_operations: operations,
                logical_bytes: bytes,
            });
            assert_eq!(
                projection.step(&source, &binding, &mut short),
                Err(StepError::Deferred)
            );
            assert!(
                short.work().record_operations <= operations && short.work().logical_bytes <= bytes
            );
            if operations == 0 || bytes == 0 {
                assert_eq!(short.work(), Default::default());
            }
            drop(projection);
            projection = PositiveProjection::open(&scratch.path(), &binding, &mut meter()).unwrap();
            assert_eq!(projection.position(&binding, &mut meter()).unwrap(), prior);
        }
        let mut exact = Meter::new(InventoryBudget {
            record_operations: used.record_operations,
            logical_bytes: used.logical_bytes,
        });
        assert_eq!(
            projection.step(&source, &binding, &mut exact).unwrap(),
            expected
        );
    }
    assert_eq!(source.snapshot().unwrap(), Some(binding.head.clone()));
    let previous = projection.position(&binding, &mut meter()).unwrap();
    let unrelated = cold::Fixture::new();
    fs::copy(&binding.path, unrelated.path()).unwrap();
    let other_source = SqliteStore::open(unrelated.path()).unwrap();
    assert!(
        matches!(projection.step(&other_source, &binding, &mut meter()),
        Err(StepError::Store(ref e)) if e.kind == StoreErrorKind::Stale)
    );
    let group = source.begin(Some(&binding.head.revision)).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "successor".into(),
                format_version: binding.head.format_version.clone(),
                consumer: binding.head.consumer.clone()
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    assert!(matches!(projection.step(&source, &binding, &mut meter()),
        Err(StepError::Store(ref e)) if e.kind == StoreErrorKind::Stale));
    assert_eq!(
        projection.position(&binding, &mut meter()).unwrap(),
        previous
    );
}

#[test]
fn pin_inventory_rejects_oversized_or_unrecognized_protected_points_before_copy() {
    use pigiron::sqlite::positive::PinBinding;
    use pigiron_consumer_pin_codec::pin_key;
    use rusqlite::{params, Connection};
    use std::num::NonZeroU128;

    let unexpected = b"consumer-invoke-1/private-unrecognized-input".to_vec();
    for (address, serial) in [
        (pin_key(NonZeroU128::new(1).unwrap()).to_vec(), true),
        (unexpected, false),
    ] {
        let (_fixture, source, projection) = seeded();
        let scratch = cold::Fixture::new();
        let bound = PinBinding {
            projection,
            lineage: [0x35; 32],
        };
        let mut graph =
            PositiveProjection::initialize_pins(&scratch.path(), &bound, &source, &mut meter())
                .unwrap();
        let db = Connection::open(&bound.projection.path).unwrap();
        if serial {
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value = zeroblob(2097152) WHERE space=0 AND key=?1",
                    params![&address]
                )
                .unwrap(),
                1
            );
        } else {
            db.execute(
                "INSERT INTO pigiron_record (space,key,value) VALUES(0,?1,zeroblob(2097152))",
                params![&address],
            )
            .unwrap();
        }
        drop(db);
        let mut rejected = false;
        for _ in 0..1024 {
            let before = graph.position(&bound.projection, &mut meter()).unwrap();
            let mut grant = meter();
            match graph.step(&source, &bound.projection, &mut grant) {
                Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt => {
                    assert!(grant.work().logical_bytes < 1024 * 1024);
                    drop(graph);
                    let reopened =
                        PositiveProjection::open_pins(&scratch.path(), &bound, &mut meter())
                            .unwrap();
                    assert_eq!(
                        reopened.position(&bound.projection, &mut meter()).unwrap(),
                        before
                    );
                    if !serial {
                        assert!(!fs::read(scratch.path())
                            .unwrap()
                            .windows(address.len())
                            .any(|bytes| bytes == address));
                    }
                    rejected = true;
                    break;
                }
                Ok(position) => assert_eq!(position.phase, Phase::Inventory),
                other => panic!(
                    "expected bounded rejection of a malformed protected record, got {other:?}"
                ),
            }
        }
        assert!(rejected);
    }
}
