//! Selected committed ownership probes for immutable BigInt wrapper data.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::{
        projection::{
            classify_projection_point,
            targets::{
                check_projection_obligation_for_format, ProjectionObligationStatus as Status,
            },
            ProjectionClassification, ProjectionFact,
        },
        Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        projection::{verify_point, ProjectionVerificationProgress},
        InventoryBudget, SqliteStore,
    },
    store::{Head, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        create_bigint_objects_compartment, evaluate, initialize_consumer_for_profile,
        DeliveryProgress, Evaluation, Lineage,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntObjects57;
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 64,
    logical_bytes: 512 * 1024,
};
const MAX: usize = 131_073;
const PREFIX: &[u8] = b"script-bigint-wrapper/";

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn seed(consumer: bool) -> (cold::Fixture, SqliteStore, Head, PointKey, PointKey) {
    let db = cold::Fixture::new();
    let store = SqliteStore::open(db.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    if consumer {
        initialize_consumer_for_profile(&mut group, Lineage::new([7; 32]), PROFILE).unwrap();
    }
    create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
    let source = "Object(0n)";
    let code = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    let (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Object(id)))) =
        evaluate(&mut group, 1, source, 100_000).unwrap()
    else {
        panic!("expected a real profile 57 wrapper");
    };
    let header = PointKey {
        space: Space::Heap,
        key: [[1].as_slice(), &id.to_bytes()].concat(),
    };
    let slot = PointKey {
        space: Space::Execution,
        key: [PREFIX, &id.to_bytes()].concat(),
    };
    publish(group, "wrapper");
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(
        head.format_version,
        if consumer {
            "57+consumer-invoke-1"
        } else {
            "57"
        }
    );
    (db, store, head, header, slot)
}

fn replace(connection: &Connection, point: &PointKey, value: Option<&[u8]>) {
    let changed = match value {
        Some(value) => connection.execute(
            "UPDATE pigiron_record SET value = ?3 WHERE space = ?1 AND key = ?2",
            params![point.space as u8, point.key, value],
        ),
        None => connection.execute(
            "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
            params![point.space as u8, point.key],
        ),
    };
    assert_eq!(changed.unwrap(), 1);
}

fn verify_both(store: &SqliteStore, head: &Head, header: &PointKey, slot: &PointKey, body: &[u8]) {
    for (key, target, status) in [
        (header, body, Status::BigIntDataPresent),
        (slot, &[0x22][..], Status::BigIntWrapperOwnerPresent),
    ] {
        let step = verify_point(store, head, key, FULL);
        let ProjectionVerificationProgress::Point {
            fact,
            outcomes,
            coverage_gaps,
        } = step.progress.unwrap()
        else {
            panic!("expected verified wrapper point")
        };
        if key == header {
            assert!(matches!(fact, ProjectionFact::BigIntWrapper { .. }));
        } else {
            assert!(matches!(fact, ProjectionFact::BigIntData { .. }));
        }
        assert!(coverage_gaps.is_empty());
        assert_eq!(
            outcomes
                .iter()
                .map(|(_, status)| *status)
                .collect::<Vec<_>>(),
            [status, Status::BigIntWrapperIssued]
        );
        assert_eq!(
            check_projection_obligation_for_format(
                &head.format_version,
                &outcomes[0].0,
                Some(target)
            )
            .unwrap(),
            status
        );
        assert_eq!(step.work.fullscan_steps, 0);
        let exact = InventoryBudget {
            record_operations: step.work.record_operations,
            logical_bytes: step.work.logical_bytes,
        };
        assert!(matches!(
            verify_point(store, head, key, exact).progress.unwrap(),
            ProjectionVerificationProgress::Point { .. }
        ));
        for short in [
            InventoryBudget {
                logical_bytes: exact.logical_bytes - 1,
                ..exact
            },
            InventoryBudget {
                record_operations: exact.record_operations - 1,
                ..exact
            },
        ] {
            assert_eq!(
                verify_point(store, head, key, short).progress.unwrap(),
                ProjectionVerificationProgress::Deferred
            );
        }
    }
}

#[test]
fn base_and_consumer_pair_validate_at_exact_grants_and_reject_stale_heads() {
    for consumer in [false, true] {
        let (db, store, head, header, slot) = seed(consumer);
        verify_both(&store, &head, &header, &slot, &[0x0d, 0x00]);
        let mut max = vec![0x77; MAX];
        max[..2].copy_from_slice(&[0x0d, 0x00]);
        replace(&Connection::open(db.path()).unwrap(), &slot, Some(&max));
        verify_both(&store, &head, &header, &slot, &max);
        publish(store.begin(Some(&head.revision)).unwrap(), "successor");
        for key in [&header, &slot] {
            let stale = verify_point(&store, &head, key, FULL);
            assert_eq!(stale.progress.unwrap_err().kind, StoreErrorKind::Stale);
        }
    }
}

#[test]
fn missing_and_malformed_ownership_fail_in_both_directions() {
    for (mutate_header, replacement, status) in [
        (false, None, Some(Status::MissingBigIntData)),
        (true, None, Some(Status::MissingBigIntWrapperOwner)),
        (true, Some(&[0x0d, 0][..]), None),
        (false, Some(&[0x22][..]), None),
        (false, Some(&[0x0d, 1][..]), None),
        (false, Some(&[0x0d, 0, 0][..]), None),
    ] {
        let (db, store, head, header, slot) = seed(false);
        let (mutated, selected) = if mutate_header {
            (&header, &slot)
        } else {
            (&slot, &header)
        };
        replace(&Connection::open(db.path()).unwrap(), mutated, replacement);
        let result = verify_point(&store, &head, selected, FULL).progress;
        if let Some(status) = status {
            assert!(
                matches!(result.unwrap(), ProjectionVerificationProgress::Point { outcomes, .. }
                if outcomes[0].1 == status)
            );
        } else {
            assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
        }
    }

    let (db, store, head, header, slot) = seed(false);
    let connection = Connection::open(db.path()).unwrap();
    replace(&connection, &slot, Some(&vec![0x41; MAX + 1]));
    for key in [&header, &slot] {
        let corrupt = verify_point(&store, &head, key, FULL);
        assert_eq!(corrupt.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert!(corrupt.work.logical_bytes < MAX as u64);
    }
    replace(&connection, &slot, Some(&[0x0d, 0]));
    for frontier in [Some(&0u64.to_be_bytes()[..]), None] {
        replace(
            &connection,
            &PointKey {
                space: Space::Allocation,
                key: b"object".to_vec(),
            },
            frontier,
        );
        for key in [&header, &slot] {
            assert_eq!(
                verify_point(&store, &head, key, FULL)
                    .progress
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
    }
}

#[test]
fn local_codec_rejects_wrong_namespace_and_addresses() {
    let mut slot = PointKey {
        space: Space::Root,
        key: [PREFIX, &1u64.to_be_bytes()].concat(),
    };
    for key in [
        slot.clone(),
        PointKey {
            space: Space::Execution,
            key: [PREFIX, &[0; 8]].concat(),
        },
        PointKey {
            space: Space::Execution,
            key: PREFIX.to_vec(),
        },
        PointKey {
            space: Space::Heap,
            key: vec![1],
        },
    ] {
        let body = if key.space == Space::Heap {
            &[0x22][..]
        } else {
            &[0x0d, 0][..]
        };
        assert_eq!(
            classify_projection_point("57", &key, body, 100)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
    slot.space = Space::Execution;
    assert!(matches!(
        classify_projection_point("57", &slot, &[0x0d, 0], 1).unwrap(),
        ProjectionClassification::Insufficient { .. }
    ));
}
