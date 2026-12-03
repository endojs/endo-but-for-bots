use super::*;
use crate::{
    heap::{Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    sqlite::InventoryBudget,
    store::{NextHead, Publication, StoreGroup},
    vm::{
        compartment_global, create_bigint_comparisons_compartment, initialize_consumer_for_profile,
        open_consumer, recover_resolver, release_resolver, retain_resolver, run_delivery,
        run_resolver_delivery, DeliveryProgress, Lineage, Origin, PinEntropy, Scalar,
    },
};
use rusqlite::Connection;

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use pigiron_consumer_pin_codec::{encode_issued, encode_pin};
use pigiron_promise_codec::{decode_reaction, encode_reaction};
use pigiron_promise_jobs::{CompartmentId, ContinuationId, ReactionAction};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-pin-proof-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create pin fixture: {error}"),
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.0.join("source.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const ENROLLED: [u8; 32] = [0x58; 32];
const SECRET: [u8; 16] = [0x5b; 16];
const LINEAGE: Lineage = Lineage::new(ENROLLED);
const ORIGIN: Origin = Origin::new(LINEAGE, 2);
const PROFILE: ScriptProfile = ScriptProfile::BigIntComparisons58;
const FULL: InventoryBudget = InventoryBudget {
    record_operations: 96,
    logical_bytes: 64 * 1024,
};
const OPEN: &str = "var reply; new Promise(resolve => { reply = resolve; });";
const REACTION: &str =
    "var reply; new Promise(resolve => { reply = resolve; }).then(x => x, x => x);";
const AWAIT: &str = r#"
    var reply;
    let awaited = new Promise(resolve => { reply = resolve; });
    async function parked() { await awaited; }
    parked();
    awaited = undefined;
"#;

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn fixture(source: &str) -> (Fixture, SqliteStore, Head, NonZeroU128) {
    let fixture = Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_bigint_comparisons_compartment(&mut group, 1, &[]).unwrap();
    create_bigint_comparisons_compartment(&mut group, 2, &[]).unwrap();
    let code = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &code, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let home = compartment_global(&mut group, 1).unwrap().unwrap();
    let origin = compartment_global(&mut group, 2).unwrap().unwrap();
    let name: Vec<_> = "reply".encode_utf16().collect();
    {
        let mut heap = Heap::for_initialization(&mut group);
        let resolver = heap.get_property(home, &name).unwrap();
        heap.set_property(origin, &name, &resolver).unwrap();
    }
    let receipt = retain_resolver(&mut group, ORIGIN, &name, PinEntropy::new(SECRET), "live")
        .unwrap()
        .unwrap();
    let serial = receipt.serial();
    {
        let mut heap = Heap::for_initialization(&mut group);
        heap.set_property(origin, &name, &Value::Undefined).unwrap();
        heap.set_property(home, &name, &Value::Undefined).unwrap();
    }
    publish(group, "live");
    drop(store);

    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    (fixture, store, head, serial)
}

fn outcome(store: &SqliteStore, head: &Head, serial: NonZeroU128) -> StepResult<PinOutcome> {
    verify(store, head, ENROLLED, serial, &mut Meter::new(FULL))
}

fn support(store: &SqliteStore, head: &Head, serial: NonZeroU128) -> PinSupport {
    let PinOutcome::Verified(support) = outcome(store, head, serial).unwrap() else {
        panic!("expected genuine pending/open fixture to verify");
    };
    support
}

fn assert_kind<T: std::fmt::Debug>(outcome: StepResult<T>, expected: StoreErrorKind) {
    let Err(StepError::Store(error)) = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(error.kind, expected, "{error:?}");
    assert!(!error.diagnostic.contains("5b5b5b"));
}

fn inspect(
    store: &SqliteStore,
    head: &Head,
    serial: NonZeroU128,
) -> StepResult<PendingResumeInspection> {
    store.inspect_pinned_pending_resume(head, ENROLLED, serial, &mut Meter::new(FULL))
}

#[test]
fn pinned_pending_resume_inspection_is_local_redacted_and_exactly_funded() {
    let (_fixture, store, head, serial) = fixture(AWAIT);
    assert_eq!(
        outcome(&store, &head, serial),
        Ok(PinOutcome::Blocker(PinCoverageGap::PendingReactions)),
    );
    let mut meter = Meter::new(FULL);
    let selected = store
        .inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut meter)
        .unwrap();
    let PendingResumeInspection::Selected {
        promise,
        continuation,
        home,
    } = selected
    else {
        panic!("{selected:?}");
    };
    assert_eq!(home, CompartmentId(1));
    let (reaction, _) = store.with_committed_read(&head, FULL, |read| {
        read.read_point(&point(Space::Execution, reaction_key(promise, 0)), Some(52))
    });
    let Some(InventoryPointProgress::Point(reaction)) = reaction.unwrap() else {
        panic!("expected the committed Resume reaction");
    };
    let reaction = decode_reaction(&reaction).unwrap();
    assert_eq!(reaction.on_fulfilled, reaction.on_rejected);
    assert_eq!(
        reaction.on_fulfilled.action,
        ReactionAction::Resume(continuation)
    );
    let work = meter.work();
    eprintln!("pending Resume inspection: {work:?}");
    assert_eq!(
        (work.fullscan_steps, work.sorts, work.autoindex_rows),
        (0, 0, 0)
    );
    let exact = InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes,
    };
    assert_eq!(exact.record_operations, 53);
    assert_eq!(exact.logical_bytes, 27_533);
    assert_eq!(
        store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut Meter::new(exact)),
        Ok(selected),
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
            store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut Meter::new(short)),
            Err(StepError::Deferred),
        );
    }
    for zero in [
        InventoryBudget {
            logical_bytes: 0,
            ..exact
        },
        InventoryBudget {
            record_operations: 0,
            ..exact
        },
    ] {
        let mut meter = Meter::new(zero);
        assert_eq!(
            store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut meter),
            Err(StepError::Deferred),
        );
        assert_eq!(meter.work(), Default::default());
    }
    assert_kind(
        store.inspect_pinned_pending_resume(&head, [0x59; 32], serial, &mut Meter::new(FULL)),
        StoreErrorKind::Conflict,
    );

    let token = recover_resolver(&store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    publish(group, "retired");
    assert_kind(inspect(&store, &head, serial), StoreErrorKind::Stale);
    let retired = store.snapshot().unwrap().unwrap();
    assert_eq!(
        inspect(&store, &retired, serial),
        Ok(PendingResumeInspection::MissingPin)
    );
}

#[test]
fn unsupported_then_and_used_gate_remain_outside_pending_resume_selection() {
    let (_fixture, store, head, serial) = fixture(REACTION);
    let mut meter = Meter::new(FULL);
    assert_eq!(
        store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut meter),
        Ok(PendingResumeInspection::Unsupported)
    );
    assert_eq!(meter.work().record_operations, 53);
    assert_eq!(meter.work().logical_bytes, 27_569);

    let (fixture, store, head, serial) = fixture(AWAIT);
    let db = Connection::open(fixture.path()).unwrap();
    let gate = with_pin_read(
        &store,
        &head,
        ENROLLED,
        &mut Meter::new(FULL),
        |read, issued| Ok(read_pin_state(read, serial, issued)?.unwrap().support.gate),
    )
    .unwrap();
    replace(&db, &point(Space::Execution, resolver_gate_key(gate)), &[1]);
    assert_eq!(
        inspect(&store, &head, serial),
        Ok(PendingResumeInspection::Unsupported)
    );
}

#[test]
fn pending_resume_rejects_malformed_members_on_both_sides_of_slot_zero() {
    let (fixture, store, head, serial) = fixture(AWAIT);
    let PendingResumeInspection::Selected { promise, .. } = inspect(&store, &head, serial).unwrap()
    else {
        panic!("expected genuine Resume reaction");
    };
    let db = Connection::open(fixture.path()).unwrap();
    let canonical = reaction_key(promise, 0);
    let mut long_key = canonical.to_vec();
    long_key.resize(16_384, 0);
    for malformed_key in [
        canonical[..17].to_vec(),
        canonical[..24].to_vec(),
        reaction_key(promise, 1).to_vec(),
        long_key,
    ] {
        db.execute(
            "INSERT INTO pigiron_record VALUES (?1, ?2, zeroblob(1048576))",
            params![Space::Execution as u8, malformed_key],
        )
        .unwrap();
        let mut meter = Meter::new(FULL);
        assert_kind(
            store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut meter),
            StoreErrorKind::Corrupt,
        );
        assert_eq!(meter.work().fullscan_steps, 0);
        assert!(meter.work().logical_bytes < 40 * 1024);
        db.execute(
            "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
            params![Space::Execution as u8, malformed_key],
        )
        .unwrap();
    }
    let key = point(Space::Execution, canonical);
    let original = replace(&db, &key, &vec![0; 1024 * 1024]);
    let mut meter = Meter::new(FULL);
    assert_kind(
        store.inspect_pinned_pending_resume(&head, ENROLLED, serial, &mut meter),
        StoreErrorKind::Corrupt,
    );
    assert!(meter.work().logical_bytes < 40 * 1024);
    let reaction = decode_reaction(&original).unwrap();
    let mut malformed = reaction;
    malformed.on_rejected.compartment = CompartmentId(2);
    let mut zero = reaction;
    zero.on_fulfilled.action = ReactionAction::Resume(ContinuationId(0));
    zero.on_rejected.action = ReactionAction::Resume(ContinuationId(0));
    let mut unissued = zero;
    unissued.on_fulfilled.action = ReactionAction::Resume(ContinuationId(u64::MAX));
    unissued.on_rejected.action = ReactionAction::Resume(ContinuationId(u64::MAX));
    for body in [
        vec![],
        encode_reaction(malformed).as_slice().to_vec(),
        encode_reaction(zero).as_slice().to_vec(),
        encode_reaction(unissued).as_slice().to_vec(),
    ] {
        replace(&db, &key, &body);
        assert_kind(inspect(&store, &head, serial), StoreErrorKind::Corrupt);
    }
    db.execute(
        "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
        params![key.space as u8, key.key],
    )
    .unwrap();
    assert_kind(inspect(&store, &head, serial), StoreErrorKind::Corrupt);
}

#[test]
fn fixed_pin_proof_is_head_bound_redacted_and_retryable() {
    let (_fixture, store, head, serial) = fixture(OPEN);
    assert_eq!(
        prove_enrollment(&store, &head, ENROLLED, &mut Meter::new(FULL)),
        Ok(())
    );
    assert!(matches!(
        prove_enrollment(&store, &head, [0x59; 32], &mut Meter::new(FULL)),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Conflict
    ));
    let mut meter = Meter::new(FULL);
    let res = verify(&store, &head, ENROLLED, serial, &mut meter).unwrap();
    let PinOutcome::Verified(witness) = res else {
        panic!("{res:?}")
    };
    assert_eq!(serial, witness.serial);
    assert_ne!(witness.origin, witness.home);
    assert_ne!(witness.resolver.to_bytes(), witness.promise.0.to_be_bytes());
    assert!(!format!("{res:?}").contains("secret"));
    let work = meter.work();
    eprintln!("cross-compartment pending/open pin selected proof: {work:?}");
    assert_eq!(
        (work.fullscan_steps, work.sorts, work.autoindex_rows),
        (0, 0, 0)
    );
    let exact = InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes,
    };
    assert_eq!(
        verify(&store, &head, ENROLLED, serial, &mut Meter::new(exact)),
        Ok(res),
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
            verify(&store, &head, ENROLLED, serial, &mut Meter::new(short)),
            Err(StepError::Deferred),
        );
    }
    let mut zero = Meter::new(InventoryBudget {
        logical_bytes: 0,
        ..exact
    });
    assert_eq!(
        verify(&store, &head, ENROLLED, serial, &mut zero),
        Err(StepError::Deferred)
    );
    assert_eq!(zero.work().record_operations, 0);
    assert_kind(
        verify(&store, &head, [0x59; 32], serial, &mut Meter::new(FULL)),
        StoreErrorKind::Conflict,
    );

    let token = recover_resolver(&store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    assert_eq!(&token.to_bytes()[48..], SECRET);
    let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
    assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
    publish(group, "retired");
    assert_kind(outcome(&store, &head, serial), StoreErrorKind::Stale);
    let retired = store.snapshot().unwrap().unwrap();
    assert_eq!(outcome(&store, &retired, serial), Ok(PinOutcome::Missing));
    let (issued, _) = store.with_committed_read(&retired, FULL, |read| {
        read.read_point(&point(Space::Root, ISSUED_KEY), Some(17))
    });
    let Some(InventoryPointProgress::Point(issued)) = issued.unwrap() else {
        panic!("expected retained issuance");
    };
    assert_eq!(decode_issued(&issued), Some(serial.get()));
}

fn replace(connection: &Connection, key: &PointKey, body: &[u8]) -> Vec<u8> {
    let old = connection
        .query_row(
            "SELECT value FROM pigiron_record WHERE space = ?1 AND key = ?2",
            params![key.space as u8, key.key],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        connection
            .execute(
                "UPDATE pigiron_record SET value = ?3 WHERE space = ?1 AND key = ?2",
                params![key.space as u8, key.key, body],
            )
            .unwrap(),
        1,
    );
    old
}

#[test]
fn malformed_selected_width_brand_frontier_and_reaction_range_fail_closed() {
    let (fixture, store, head, serial) = fixture(OPEN);
    let witness = support(&store, &head, serial);
    let db = Connection::open(fixture.path()).unwrap();
    let pin = point(Space::Root, pin_key(serial));
    let pin_body: Vec<u8> = db
        .query_row(
            "SELECT value FROM pigiron_record WHERE space = 0 AND key = ?1",
            [&pin.key],
            |row| row.get(0),
        )
        .unwrap();
    let original = decode_pin(&pin_body).unwrap();
    for wrong in [
        PinRecord {
            home: 2,
            ..original
        },
        PinRecord {
            kind: PinKind::Reject,
            ..original
        },
    ] {
        replace(&db, &pin, &encode_pin(&wrong));
        assert_kind(outcome(&store, &head, serial), StoreErrorKind::Corrupt);
        replace(&db, &pin, &pin_body);
    }

    for (key, invalid) in [
        (point(Space::Root, pin_key(serial)), vec![0x5b; 1024 * 1024]),
        (point(Space::Root, ISSUED_KEY), encode_issued(0).to_vec()),
        (global_identity_key(witness.origin), vec![0]),
        (
            object_key(ObjectId::from_bytes(witness.promise.0.to_be_bytes()), 1),
            vec![4],
        ),
        (resolver_key(witness.resolver), vec![0; 25]),
        (
            point(Space::Execution, resolver_gate_key(witness.gate)),
            vec![2],
        ),
        (point(Space::Allocation, b"object"), vec![0; 8]),
        (allocation_key(), vec![0; 8]),
    ] {
        let old = replace(&db, &key, &invalid);
        let mut meter = Meter::new(FULL);
        assert_kind(
            verify(&store, &head, ENROLLED, serial, &mut meter),
            StoreErrorKind::Corrupt,
        );
        assert!(meter.work().logical_bytes < FULL.logical_bytes);
        replace(&db, &key, &old);
    }

    for key in intrinsic_resolver_exclusions(witness.resolver) {
        assert_eq!(
            db.execute(
                "INSERT INTO pigiron_record VALUES (?1, ?2, X'')",
                params![key.space as u8, key.key],
            )
            .unwrap(),
            1,
        );
        assert_kind(outcome(&store, &head, serial), StoreErrorKind::Corrupt);
        assert_eq!(
            db.execute(
                "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
                params![key.space as u8, key.key],
            )
            .unwrap(),
            1,
        );
    }
    let key = reaction_key(witness.promise, 0);
    for key in [&key[..17], &key[..]] {
        db.execute(
            "INSERT INTO pigiron_record VALUES (?1, ?2, zeroblob(1048576))",
            params![Space::Execution as u8, key],
        )
        .unwrap();
        let mut meter = Meter::new(FULL);
        assert_kind(
            verify(&store, &head, ENROLLED, serial, &mut meter),
            StoreErrorKind::Corrupt,
        );
        assert_eq!(meter.work().fullscan_steps, 0);
        db.execute(
            "DELETE FROM pigiron_record WHERE space = ?1 AND key = ?2",
            params![Space::Execution as u8, key],
        )
        .unwrap();
    }
}

#[test]
fn nonempty_and_settled_dependencies_are_blockers() {
    let (_fixture, store, head, serial) = fixture(REACTION);
    assert_eq!(
        outcome(&store, &head, serial),
        Ok(PinOutcome::Blocker(PinCoverageGap::PendingReactions)),
    );

    let (fixture, store, head, serial) = fixture(OPEN);
    let witness = support(&store, &head, serial);
    let db = Connection::open(fixture.path()).unwrap();
    let gate = point(Space::Execution, resolver_gate_key(witness.gate));
    let open = replace(&db, &gate, &[1]);
    assert_eq!(
        outcome(&store, &head, serial),
        Ok(PinOutcome::Blocker(PinCoverageGap::UsedGate)),
    );
    replace(&db, &gate, &open);
    drop(db);

    let token = recover_resolver(&store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
    assert!(matches!(
        run_resolver_delivery(
            &mut group,
            ORIGIN,
            &token,
            Scalar::NumberBits(42.0f64.to_bits()),
            10_000
        )
        .unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "settled");
    let settled = store.snapshot().unwrap().unwrap();
    assert_eq!(
        outcome(&store, &settled, serial),
        Ok(PinOutcome::Blocker(PinCoverageGap::SettledPromise)),
    );
}
