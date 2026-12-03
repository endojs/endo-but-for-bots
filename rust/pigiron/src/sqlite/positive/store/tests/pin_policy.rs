use std::num::NonZeroU128;

use pigiron_consumer_pin_codec::pin_key;
use pigiron_promise_codec::ResolverGateId;
use pigiron_promise_jobs::PromiseId;

use crate::heap::ObjectId;

use super::*;

fn enrollment(fixture: &Fixture) -> PinBinding {
    PinBinding {
        projection: fixture.binding(),
        lineage: [23; 32],
    }
}

fn serial(id: u128) -> NonZeroU128 {
    NonZeroU128::new(id).unwrap()
}

fn pin(id: u128) -> PointKey {
    PointKey {
        space: Space::Root,
        key: pin_key(serial(id)).to_vec(),
    }
}

fn support() -> PinWitness {
    PinWitness {
        resolver: ObjectId::from_bytes(2u64.to_be_bytes()),
        promise: PromiseId(3),
        gate: ResolverGateId(4),
        origin: ObjectId::from_bytes(5u64.to_be_bytes()),
        home: ObjectId::from_bytes(6u64.to_be_bytes()),
    }
}

fn counts(path: &Path) -> (u64, u64, u64) {
    Connection::open(path)
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM roots), (SELECT count(*) FROM edges),
                    (SELECT count(*) FROM pin_provenance)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

#[test]
fn pin_policy_binding_rejects_cross_policy_and_wrong_enrollment() {
    let fixture = Fixture::new();
    let pins = enrollment(&fixture);
    let mut wrong = pins.clone();
    wrong.lineage = [24; 32];
    let legacy_path = fixture.0.join("base.sqlite");
    let pins_path = fixture.0.join("pins.sqlite");
    let legacy = Scratch::initialize(&legacy_path, &pins.projection, &mut full()).unwrap();
    assert_eq!(legacy.pin_lineage(), None);
    let scratch = Scratch::initialize_pins(&pins_path, &pins, &mut full()).unwrap();
    assert_eq!(scratch.pin_lineage(), Some(pins.lineage));
    assert!(matches!(
        Scratch::open_pins(&legacy_path, &pins, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert!(matches!(
        Scratch::open(&pins_path, &pins.projection, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert!(matches!(
        Scratch::open_pins(&pins_path, &wrong, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Conflict
    ));
    drop(scratch);
    let reopened = Scratch::open_pins(&pins_path, &pins, &mut full()).unwrap();
    assert_eq!(reopened.pin_lineage(), Some(pins.lineage));
}

#[test]
fn pin_root_edge_and_redacted_witness_install_in_one_transaction() {
    let fixture = Fixture::new();
    let pins = enrollment(&fixture);
    let binding = &pins.projection;
    let path = fixture.0.join("pins.sqlite");
    let mut scratch = Scratch::initialize_pins(&path, &pins, &mut full()).unwrap();
    let mut position = scratch.position(binding, &mut full()).unwrap();

    let mut wrong_space = pin(1);
    wrong_space.space = Space::Execution;
    let mut malformed = pin(1);
    // Recognizable bytes emulate accidental persistence of a malformed address.
    malformed.key.extend(b"fixture-secret!!!");
    for key in [&wrong_space, &malformed] {
        assert!(matches!(
            scratch.stage(
                binding,
                &position,
                Some(&key.key),
                Some((key, Classification::Candidate(PIN_CANDIDATE))),
                &mut full(),
            ),
            Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
        ));
        assert_eq!(scratch.position(binding, &mut full()).unwrap(), position);
    }
    assert!(!fs::read(&path)
        .unwrap()
        .windows(17)
        .any(|window| window == b"fixture-secret!!!"));

    for id in [1, 2, 3] {
        let key = pin(id);
        position = scratch
            .stage(
                binding,
                &position,
                Some(&[id as u8]),
                Some((&key, Classification::Candidate(PIN_CANDIDATE))),
                &mut full(),
            )
            .unwrap();
    }
    position = scratch
        .stage(binding, &position, None, None, &mut full())
        .unwrap();
    let first = scratch
        .next_candidate(binding, &mut full())
        .unwrap()
        .unwrap();
    assert_eq!(first.key, pin(1));
    assert!(matches!(
        scratch.verify(
            binding, &position, &first, Disposition::Root(object(2)), true, &mut full(),
        ),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert!(matches!(
        scratch.pin_witness(binding, serial(1), &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));

    // Fail on provenance insertion, after the transaction staged the root and edge.
    let fault = Connection::open(&path).unwrap();
    fault
        .execute_batch(
            "CREATE TRIGGER fail_pin BEFORE INSERT ON pin_provenance
         BEGIN SELECT RAISE(ABORT, 'fixture interruption'); END;",
        )
        .unwrap();
    assert!(scratch
        .verify_pin(binding, &position, &first, Some(support()), &mut full())
        .is_err());
    assert_eq!(counts(&path), (0, 0, 0));
    assert_eq!(scratch.position(binding, &mut full()).unwrap(), position);
    fault.execute_batch("DROP TRIGGER fail_pin").unwrap();
    drop(fault);
    drop(scratch);

    let mut scratch = Scratch::open_pins(&path, &pins, &mut full()).unwrap();
    assert_eq!(scratch.position(binding, &mut full()).unwrap(), position);
    assert_eq!(
        scratch.next_candidate(binding, &mut full()).unwrap(),
        Some(first.clone())
    );
    let mut actual = full();
    position = scratch
        .verify_pin(binding, &position, &first, Some(support()), &mut actual)
        .unwrap();
    assert_eq!(counts(&path), (1, 1, 1));
    assert_eq!(position.blockers, 1);
    let exact = InventoryBudget {
        record_operations: actual.work().record_operations,
        logical_bytes: actual.work().logical_bytes,
    };
    assert!(exact.record_operations <= 28);
    assert_eq!(actual.work().fullscan_steps, 0);
    assert_eq!(actual.work().sorts, 0);
    assert_eq!(actual.work().autoindex_rows, 0);

    let second = scratch
        .next_candidate(binding, &mut full())
        .unwrap()
        .unwrap();
    assert_eq!(second.key, pin(2));
    for short in [
        InventoryBudget {
            record_operations: exact.record_operations - 1,
            ..exact
        },
        InventoryBudget {
            logical_bytes: exact.logical_bytes - 1,
            ..exact
        },
    ] {
        assert!(matches!(
            scratch.verify_pin(
                binding,
                &position,
                &second,
                Some(support()),
                &mut Meter::new(short)
            ),
            Err(StepError::Deferred)
        ));
        assert_eq!(counts(&path), (1, 1, 1));
        assert_eq!(scratch.position(binding, &mut full()).unwrap(), position);
    }
    position = scratch
        .verify_pin(
            binding,
            &position,
            &second,
            Some(support()),
            &mut Meter::new(exact),
        )
        .unwrap();
    assert_eq!(counts(&path), (1, 1, 2));
    let unsupported = scratch
        .next_candidate(binding, &mut full())
        .unwrap()
        .unwrap();
    assert_eq!(unsupported.key, pin(3));
    position = scratch
        .verify_pin(binding, &position, &unsupported, None, &mut full())
        .unwrap();
    assert_eq!(counts(&path), (1, 1, 2));
    position = scratch.freeze(binding, &position, &mut full()).unwrap();
    assert_eq!(position.blockers, 3);
    drop(scratch);

    let scratch = Scratch::open_pins(&path, &pins, &mut full()).unwrap();
    assert_eq!(scratch.position(binding, &mut full()).unwrap(), position);
    for id in [1, 2] {
        assert_eq!(
            scratch
                .pin_witness(binding, serial(id), &mut full())
                .unwrap(),
            Some(support())
        );
    }
    assert_eq!(
        scratch
            .pin_witness(binding, serial(3), &mut full())
            .unwrap(),
        None
    );
    assert_eq!(
        scratch.next_root(binding, None, &mut full()).unwrap(),
        Some(object(2))
    );
    assert_eq!(
        scratch
            .next_edge(binding, object(2), None, &mut full())
            .unwrap(),
        Some(object(3))
    );
    let mut issue = None;
    for id in [1, 2, 3] {
        issue = scratch
            .next_issue(binding, issue.as_ref(), &mut full())
            .unwrap();
        assert_eq!(issue, Some(pin(id)));
    }
    assert!(scratch
        .next_issue(binding, issue.as_ref(), &mut full())
        .unwrap()
        .is_none());
}
