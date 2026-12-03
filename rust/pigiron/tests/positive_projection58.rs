//! Bounded positive object-path proofs from a real profile 58 consumer checkpoint.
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
            targets::{ProjectionObligationRole as Role, ProjectionObligationStatus as Status},
            ProjectionDescriptorKind, ProjectionEdge, ProjectionFact,
        },
        Heap, ObjectId, Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{
        projection::{verify_point, ProjectionCoverageGap, ProjectionVerificationProgress},
        InventoryBudget, SqliteStore,
    },
    store::{
        Head, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::{
        create_bigint_comparisons_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, DeliveryProgress, Evaluation, Lineage,
    },
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::BigIntComparisons58;
const ENROLLMENT: Lineage = Lineage::new([58; 32]);
const FORMAT: &str = BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT;
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 40,
    logical_bytes: 512 * 1024,
};
const GUEST: &str = r#"
    'use strict';
    const wrapped = Object(9007199254740993n);
    const anchor = {
        selected: wrapped,
        get accessor() { return wrapped; },
        scalar: 1n,
    };
    anchor.self = anchor;
    let finish;
    const waiting = new Promise(resolve => { finish = resolve; });
    async function witness() {
        const kept = anchor;
        return await waiting > kept.selected;
    }
    witness();
    anchor;
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FORMAT.into(),
                consumer: vec![58],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn root_key() -> PointKey {
    PointKey {
        space: Space::Root,
        key: b"heap:positive-58".to_vec(),
    }
}

fn seed() -> (cold::Fixture, SqliteStore, Head, ObjectId) {
    let db = cold::Fixture::new();
    let store = SqliteStore::open(db.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, ENROLLMENT, PROFILE).unwrap();
    create_bigint_comparisons_compartment(&mut group, 1, &[]).unwrap();
    let code = compile_artifact_for_profile(GUEST, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    let (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Object(anchor)))) =
        evaluate(&mut group, 1, GUEST, 100_000).unwrap()
    else {
        panic!("expected real consumer fixture to park and return an object");
    };
    Heap::for_initialization(&mut group)
        .set_root("positive-58", &Value::Object(anchor))
        .unwrap();
    publish(group, "parked");
    drop(store);
    let store = SqliteStore::open(db.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, FORMAT);
    (db, store, head, anchor)
}

fn object_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [[1].as_slice(), &id.to_bytes()].concat(),
    }
}

fn property_key(id: ObjectId, name: &str) -> PointKey {
    let mut key = vec![2];
    key.extend(id.to_bytes());
    key.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn roles(
    store: &SqliteStore,
    head: &Head,
    key: &PointKey,
    expected: &[(Role, Status)],
    gaps: &[ProjectionCoverageGap],
) -> ProjectionFact {
    let step = verify_point(store, head, key, FULL);
    assert_eq!(step.work.fullscan_steps, 0);
    assert_eq!(step.work.sorts, 0);
    let point = step.progress.unwrap();
    let ProjectionVerificationProgress::Point {
        ref fact,
        ref outcomes,
        ref coverage_gaps,
    } = point
    else {
        panic!("expected a verified point, got {point:?}");
    };
    assert_eq!(coverage_gaps, gaps);
    assert_eq!(
        outcomes
            .iter()
            .map(|(obligation, status)| (obligation.role, *status))
            .collect::<Vec<_>>(),
        expected
    );
    let exact = InventoryBudget {
        record_operations: step.work.record_operations,
        logical_bytes: step.work.logical_bytes,
    };
    assert_eq!(
        verify_point(store, head, key, exact).progress.unwrap(),
        point
    );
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
    fact.clone()
}

fn selected(store: &SqliteStore, head: &Head, anchor: ObjectId) -> ObjectId {
    let fact = roles(
        store,
        head,
        &property_key(anchor, "selected"),
        &[
            (Role::DescriptorOwner, Status::HeaderPresent),
            (Role::DescriptorValue, Status::HeaderPresent),
            (Role::ObjectAllocation, Status::ObjectIssued),
            (Role::ObjectAllocation, Status::ObjectIssued),
        ],
        &[ProjectionCoverageGap::OwnKeyIndex],
    );
    let ProjectionFact::Property {
        owner,
        kind: ProjectionDescriptorKind::Data,
        edges,
        ..
    } = fact
    else {
        panic!("expected own data descriptor")
    };
    assert_eq!(owner, anchor);
    let [ProjectionEdge::Object(wrapper)] = edges.as_slice() else {
        panic!("expected wrapper edge")
    };
    *wrapper
}

#[test]
fn real_consumer_proves_named_root_descriptor_and_wrapper_ownership() {
    let (db, store, head, anchor) = seed();
    assert_eq!(
        roles(
            &store,
            &head,
            &root_key(),
            &[
                (Role::RootValue, Status::HeaderPresent),
                (Role::ObjectAllocation, Status::ObjectIssued),
            ],
            &[]
        ),
        ProjectionFact::NamedRoot {
            name: "positive-58".into(),
            edges: vec![ProjectionEdge::Object(anchor)],
        },
    );
    roles(
        &store,
        &head,
        &object_key(anchor),
        &[(Role::ObjectAllocation, Status::ObjectIssued)],
        &[],
    );
    let wrapper = selected(&store, &head, anchor);
    let scalar = PointKey {
        space: Space::Execution,
        key: [b"script-bigint-wrapper/".as_slice(), &wrapper.to_bytes()].concat(),
    };
    assert_eq!(
        roles(
            &store,
            &head,
            &object_key(wrapper),
            &[
                (Role::BigIntData, Status::BigIntDataPresent),
                (Role::BigIntWrapperAllocation, Status::BigIntWrapperIssued),
            ],
            &[]
        ),
        ProjectionFact::BigIntWrapper { owner: wrapper },
    );
    assert_eq!(
        roles(
            &store,
            &head,
            &scalar,
            &[
                (Role::BigIntWrapperOwner, Status::BigIntWrapperOwnerPresent),
                (Role::BigIntWrapperAllocation, Status::BigIntWrapperIssued),
            ],
            &[]
        ),
        ProjectionFact::BigIntData { owner: wrapper },
    );
    roles(
        &store,
        &head,
        &property_key(anchor, "self"),
        &[
            (Role::DescriptorOwner, Status::HeaderPresent),
            (Role::DescriptorValue, Status::HeaderPresent),
            (Role::ObjectAllocation, Status::ObjectIssued),
        ],
        &[ProjectionCoverageGap::OwnKeyIndex],
    );
    for name in ["accessor", "scalar"] {
        assert_eq!(
            roles(
                &store,
                &head,
                &property_key(anchor, name),
                &[],
                &[ProjectionCoverageGap::SourceFamily]
            ),
            ProjectionFact::CoverageBlocker,
        );
    }
    let conn = Connection::open(db.path()).unwrap();
    let pending = PointKey {
        space: Space::Root,
        key: conn
            .query_row(
                "SELECT key FROM pigiron_record WHERE space = 0 AND key >= ?1 AND key < ?2 LIMIT 1",
                params![b"script-async/".as_slice(), b"script-async0".as_slice()],
                |row| row.get(0),
            )
            .unwrap(),
    };
    assert!(pending.key.starts_with(b"script-async/"));
    roles(
        &store,
        &head,
        &pending,
        &[],
        &[ProjectionCoverageGap::SourceFamily],
    );
    assert_eq!(
        classify_projection_point("58", &scalar, &[0x0d, 0], 128)
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );

    publish(open_consumer(&store, &head, ENROLLMENT).unwrap(), "next");
    assert_eq!(
        verify_point(&store, &head, &root_key(), FULL)
            .progress
            .unwrap_err()
            .kind,
        StoreErrorKind::Stale,
    );
}

#[test]
fn missing_headers_and_bad_frontiers_never_verify_a_complete_path() {
    let (db, store, head, anchor) = seed();
    let wrapper = selected(&store, &head, anchor);
    let conn = Connection::open(db.path()).unwrap();
    let descriptor = property_key(anchor, "selected");
    conn.pragma_update(None, "user_version", 2).unwrap();
    assert_eq!(
        verify_point(&store, &head, &descriptor, FULL)
            .progress
            .unwrap_err()
            .kind,
        StoreErrorKind::Stale,
    );
    conn.pragma_update(None, "user_version", 3).unwrap();

    assert_eq!(
        conn.execute(
            "DELETE FROM pigiron_record WHERE space = 1 AND key = ?1",
            [&object_key(wrapper).key],
        )
        .unwrap(),
        1,
    );
    roles(
        &store,
        &head,
        &descriptor,
        &[
            (Role::DescriptorOwner, Status::HeaderPresent),
            (Role::DescriptorValue, Status::MissingHeader),
            (Role::ObjectAllocation, Status::ObjectIssued),
            (Role::ObjectAllocation, Status::ObjectIssued),
        ],
        &[ProjectionCoverageGap::OwnKeyIndex],
    );

    assert_eq!(
        conn.execute(
            "DELETE FROM pigiron_record WHERE space = 1 AND key = ?1",
            [&object_key(anchor).key],
        )
        .unwrap(),
        1,
    );
    roles(
        &store,
        &head,
        &root_key(),
        &[
            (Role::RootValue, Status::MissingHeader),
            (Role::ObjectAllocation, Status::ObjectIssued),
        ],
        &[],
    );

    assert_eq!(
        conn.execute(
            "UPDATE pigiron_record SET value = ?1 WHERE space = 4 AND key = ?2",
            params![0u64.to_be_bytes(), b"object".as_slice()],
        )
        .unwrap(),
        1,
    );
    for key in [&root_key(), &descriptor] {
        assert_eq!(
            verify_point(&store, &head, key, FULL)
                .progress
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }
}
