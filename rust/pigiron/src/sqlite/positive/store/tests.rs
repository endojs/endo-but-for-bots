use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::sqlite::InventoryBudget;

const FULL: InventoryBudget = InventoryBudget {
    record_operations: 64,
    logical_bytes: 64 * 1024,
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-positive-scratch-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create scratch directory: {error}"),
            }
        }
    }

    fn binding(&self) -> Binding {
        Binding {
            generation: [4; 32],
            path: self.0.join("source.sqlite"),
            source: InventorySourceId([7; 32]),
            head: Head {
                revision: "rev\0測".into(),
                format_version: BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT.into(),
                frontier: "0".into(),
                consumer: vec![3, 0, 5],
            },
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn full() -> Meter {
    Meter::new(FULL)
}

fn key(byte: u8) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: vec![byte],
    }
}

fn object(byte: u8) -> NodeId {
    let mut value = [0; 32];
    value[0] = 1;
    value[31] = byte;
    NodeId(value)
}

#[test]
fn exact_stage_budget_and_binding_cas_survive_reopen() {
    let fixture = Fixture::new();
    let binding = fixture.binding();
    let path = fixture.0.join("scratch.sqlite");
    let mut exhausted = Meter::new(InventoryBudget {
        logical_bytes: 0,
        ..FULL
    });
    assert!(matches!(
        Scratch::initialize(&path, &binding, &mut exhausted),
        Err(StepError::Deferred)
    ));
    assert_eq!(exhausted.work(), Default::default());
    assert!(!path.exists());

    let mut scratch = Scratch::initialize(&path, &binding, &mut full()).unwrap();
    let before = scratch.position(&binding, &mut full()).unwrap();
    assert_eq!(before.version, 0);
    assert!(matches!(
        Scratch::initialize(&path, &binding, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Conflict
    ));
    let mut other =
        Scratch::initialize(&fixture.0.join("measure.sqlite"), &binding, &mut full()).unwrap();
    let issue = key(17);
    let bookmark = [4; 299];
    let mut measured = full();
    let after = other
        .stage(
            &binding,
            &before,
            Some(&bookmark),
            Some((&issue, Classification::Blocked)),
            &mut measured,
        )
        .unwrap();
    let work = measured.work();
    let mut short = Meter::new(InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes - 1,
    });
    assert!(matches!(
        scratch.stage(
            &binding,
            &before,
            Some(&bookmark),
            Some((&issue, Classification::Blocked)),
            &mut short
        ),
        Err(StepError::Deferred)
    ));
    drop(scratch);
    let mut scratch = Scratch::open(&path, &binding, &mut full()).unwrap();
    assert_eq!(scratch.position(&binding, &mut full()).unwrap(), before);
    assert_eq!(
        scratch.next_issue(&binding, None, &mut full()).unwrap(),
        None
    );
    let mut exact = Meter::new(InventoryBudget {
        record_operations: work.record_operations,
        logical_bytes: work.logical_bytes,
    });
    assert_eq!(
        scratch
            .stage(
                &binding,
                &before,
                Some(&bookmark),
                Some((&issue, Classification::Blocked)),
                &mut exact
            )
            .unwrap(),
        after
    );

    assert!(matches!(
        scratch.stage(&binding, &before, Some(b"next"), None, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    assert!(matches!(
        scratch.stage(&binding, &after, Some(b"next"), Some((&issue, Classification::Blocked)), &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert_eq!(scratch.position(&binding, &mut full()).unwrap(), after);
    assert_eq!(
        scratch.next_issue(&binding, None, &mut full()).unwrap(),
        Some(issue.clone())
    );
    assert_eq!(
        scratch
            .next_issue(&binding, Some(&issue), &mut full())
            .unwrap(),
        None
    );

    let replacement = Binding {
        source: InventorySourceId([8; 32]),
        ..binding.clone()
    };
    assert!(matches!(
        Scratch::open(&path, &replacement, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    let other_spelling = Binding {
        path: fixture.0.join("./source.sqlite"),
        ..binding.clone()
    };
    assert_eq!(binding.path, other_spelling.path);
    assert_ne!(binding, other_spelling);
    assert!(matches!(
        scratch.position(&other_spelling, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
}

#[test]
fn verification_and_freeze_publish_only_ordered_verified_facts() {
    let fixture = Fixture::new();
    let binding = fixture.binding();
    let path = fixture.0.join("scratch.sqlite");
    let mut scratch = Scratch::initialize(&path, &binding, &mut full()).unwrap();
    use crate::heap::{bigint_wrapper::wrapper_key, ObjectId};
    let scalar = wrapper_key(ObjectId::from_bytes(2u64.to_be_bytes()));
    let candidate_key = |ordinal| {
        if ordinal == 3 {
            scalar.clone()
        } else {
            key(ordinal)
        }
    };

    let mut position = scratch.position(&binding, &mut full()).unwrap();
    for ordinal in [4, 2, 1, 3] {
        position = scratch
            .stage(
                &binding,
                &position,
                Some(&[ordinal]),
                Some((&candidate_key(ordinal), Classification::Candidate(ordinal))),
                &mut full(),
            )
            .unwrap();
    }
    position = scratch
        .stage(&binding, &position, None, None, &mut full())
        .unwrap();
    assert!(matches!(
        scratch.freeze(&binding, &position, &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Stale
    ));
    for (ordinal, disposition) in [
        (1, Disposition::Root(object(1))),
        (
            2,
            Disposition::Edge {
                source: object(1),
                target: object(2),
            },
        ),
        (
            4,
            Disposition::Edge {
                source: object(1),
                target: object(2),
            },
        ),
        (3, Disposition::Wrapper { owner: object(2) }),
    ] {
        let candidate = scratch
            .next_candidate(&binding, &mut full())
            .unwrap()
            .unwrap();
        assert_eq!(candidate.key, candidate_key(ordinal));
        if ordinal == 3 {
            assert!(matches!(
                scratch.verify(&binding, &position, &candidate, Disposition::Wrapper { owner: object(9) }, false, &mut full()),
                Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
            ));
        }
        assert_eq!(candidate.kind, ordinal);
        position = scratch
            .verify(
                &binding,
                &position,
                &candidate,
                disposition,
                ordinal == 2,
                &mut full(),
            )
            .unwrap();
    }
    assert!(scratch
        .next_candidate(&binding, &mut full())
        .unwrap()
        .is_none());
    assert_eq!(position.blockers, 1);
    assert!(scratch.next_root(&binding, None, &mut full()).is_err());
    let frozen = scratch.freeze(&binding, &position, &mut full()).unwrap();
    drop(scratch);

    let scratch = Scratch::open(&path, &binding, &mut full()).unwrap();
    assert_eq!(scratch.position(&binding, &mut full()).unwrap(), frozen);
    assert_eq!(
        scratch.next_root(&binding, None, &mut full()).unwrap(),
        Some(object(1))
    );
    assert_eq!(
        scratch
            .next_root(&binding, Some(object(1)), &mut full())
            .unwrap(),
        None
    );
    assert_eq!(
        scratch
            .next_edge(&binding, object(1), None, &mut full())
            .unwrap(),
        Some(object(2))
    );
    assert_eq!(
        scratch
            .next_edge(&binding, object(1), Some(object(2)), &mut full())
            .unwrap(),
        None
    );
    assert_eq!(
        scratch
            .wrapper_owner(&binding, &scalar, &mut full())
            .unwrap(),
        Some(object(2))
    );
    assert_eq!(
        scratch.next_issue(&binding, None, &mut full()).unwrap(),
        Some(key(2))
    );
}

#[test]
fn ordered_successors_seek_on_both_index_columns() {
    let fixture = Fixture::new();
    let binding = fixture.binding();
    let scratch =
        Scratch::initialize(&fixture.0.join("scratch.sqlite"), &binding, &mut full()).unwrap();
    for query in [ISSUE_AFTER_WIDTH, ISSUE_AFTER_POINT, EDGE_AFTER] {
        let mut explained = scratch
            .connection
            .prepare(&format!("EXPLAIN {query}"))
            .unwrap();
        let opcodes = explained
            .query_map(params![1, &[1u8; 32][..]], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, Option<String>>(5)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            opcodes.iter().any(|(opcode, width)| {
                matches!(opcode.as_str(), "SeekGT" | "SeekGE") && width.as_deref() == Some("2")
            }),
            "{query} {opcodes:?}"
        );
    }
}

#[test]
fn persisted_cursor_width_and_version_overflow_fail_before_publication() {
    let fixture = Fixture::new();
    let binding = fixture.binding();
    let path = fixture.0.join("scratch.sqlite");
    let mut scratch = Scratch::initialize(&path, &binding, &mut full()).unwrap();
    scratch
        .connection
        .execute(
            "UPDATE projection_state SET cursor=zeroblob(1048576) WHERE id=1",
            [],
        )
        .unwrap();
    let mut meter = full();
    assert!(matches!(
        scratch.position(&binding, &mut meter),
        Err(StepError::Deferred)
    ));
    assert!(meter.work().logical_bytes < 1024);

    scratch
        .connection
        .execute(
            "UPDATE projection_state SET cursor=NULL,version=?1 WHERE id=1",
            [&u64::MAX.to_be_bytes()[..]],
        )
        .unwrap();
    let terminal = scratch.position(&binding, &mut full()).unwrap();
    assert_eq!(terminal.version, u64::MAX);
    let issue = key(1);
    assert!(matches!(
        scratch.stage(&binding, &terminal, Some(b"continue"), Some((&issue, Classification::Blocked)), &mut full()),
        Err(StepError::Store(error)) if error.kind == StoreErrorKind::Corrupt
    ));
    assert_eq!(scratch.position(&binding, &mut full()).unwrap(), terminal);
    assert_eq!(
        scratch.next_issue(&binding, None, &mut full()).unwrap(),
        None
    );
}

mod pin_policy;
