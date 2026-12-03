use super::*;
use pigiron::{
    heap::{
        projection::{classify_projection_point, ProjectionClassification, ProjectionFact},
        BigInt, DynamicSymbolId, Native, ObjectKind,
    },
    sqlite::{
        classify_async_frame_slot, classify_point,
        projection::{ingest_next, ProjectionProgress, ProjectionWorkspace},
        AsyncFrameSlotCandidate, AsyncFrameSlotKind, AsyncFrameSlotProgress, AsyncFrameSlotStep,
        AsyncFrameValueEncoding, InventoryPointProgress, InventorySourceId, InventoryWork,
        PointEdge, PointRole,
    },
    store::{
        StoreErrorKind, CONSUMER_MESSAGE_DELIVERY_FORMAT, EXACT_MATH_FORMAT,
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    },
};
use pigiron_promise_jobs::ContinuationId;

const SCOPE: &[u8] = b"script-async-scope/";
const VALUE: &[u8] = b"script-async-value/";

fn slot(family: &[u8], frame: ContinuationId, index: u32) -> PointKey {
    named_execution(
        family,
        &[&frame.0.to_be_bytes()[..], &index.to_be_bytes()].concat(),
    )
}

fn inspect(key: &PointKey, value: &[u8]) -> AsyncFrameSlotStep {
    let bytes = 1 + key.key.len() as u64 + value.len() as u64;
    let step = classify_async_frame_slot(
        OBJECT_METHODS_FORMAT,
        key,
        value,
        InventoryBudget {
            record_operations: 1,
            logical_bytes: bytes,
        },
    );
    assert_eq!(
        step.work,
        InventoryWork {
            record_operations: 1,
            logical_bytes: bytes,
            ..InventoryWork::default()
        }
    );
    step
}

fn candidate(key: &PointKey, value: &[u8]) -> AsyncFrameSlotCandidate {
    match inspect(key, value).progress.unwrap() {
        AsyncFrameSlotProgress::Candidate(candidate) => candidate,
        other => panic!("expected candidate, got {other:?}"),
    }
}

#[test]
fn reopened_frame_scope_and_value_candidates_match_five_reached_points() {
    let scratch = Scratch::new();
    let (reader, [awaited, held, _, orphan]) = checkpoint(&scratch, allocation::SUSPENDED, &[]);
    let points = inventory(&reader);
    let ReactionAction::Resume(frame) = decode_reaction(&points[&reaction(awaited, 0)])
        .unwrap()
        .on_fulfilled
        .action
    else {
        panic!("expected await reaction");
    };
    let reachability = reach(&points);
    reached(&reachability, key(1, held));
    unreached(&points, &reachability, key(1, orphan));
    assert_eq!(
        points
            .keys()
            .filter(|key| key.space == Space::Execution
                && (key.key.starts_with(SCOPE) || key.key.starts_with(VALUE)))
            .count(),
        5
    );
    let source = scratch.0.join("store.sqlite");
    let evidence = scratch.0.join("frame-evidence.sqlite");
    let source_id = InventorySourceId([0xb7; 32]);
    let head = reader.snapshot().unwrap().unwrap();
    let mut workspace =
        ProjectionWorkspace::initialize(&evidence, &source, source_id, &head).unwrap();
    let budget = InventoryBudget {
        record_operations: 64,
        logical_bytes: 512 * 1024,
    };
    loop {
        let step = ingest_next(&reader, &mut workspace, &head, source_id, budget);
        match step.progress.unwrap() {
            ProjectionProgress::Point | ProjectionProgress::RangeBoundary => (),
            ProjectionProgress::ScanExhausted => break,
            ProjectionProgress::Deferred => panic!("frame evidence exceeded its grant"),
        }
    }
    drop(workspace);
    let workspace = ProjectionWorkspace::open(&evidence, &source, source_id, &head).unwrap();
    let environment = ObjectId::from_bytes(20_u64.to_be_bytes());
    reached(&reachability, key(1, environment));
    for (family, index, kind, edge) in [
        (
            SCOPE,
            0,
            AsyncFrameSlotKind::Scope,
            Some(PointEdge::Object(environment)),
        ),
        (SCOPE, 1, AsyncFrameSlotKind::Scope, None),
        (
            VALUE,
            0,
            AsyncFrameSlotKind::Value(AsyncFrameValueEncoding::Empty),
            None,
        ),
        (
            VALUE,
            1,
            AsyncFrameSlotKind::Value(AsyncFrameValueEncoding::Empty),
            None,
        ),
        (
            VALUE,
            2,
            AsyncFrameSlotKind::Value(AsyncFrameValueEncoding::Required),
            None,
        ),
    ] {
        let at = slot(family, frame, index);
        let bytes = &points[&at];
        let expected = AsyncFrameSlotCandidate {
            owner: frame,
            index,
            kind,
            edge,
        };
        assert_eq!(candidate(&at, bytes), expected);
        assert_eq!(
            workspace.staged_fact(&at).unwrap(),
            Some(ProjectionFact::AsyncFrameSlot {
                candidate: expected,
                record: bytes.clone(),
            })
        );
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, &at, bytes).unwrap(),
            PointRole::Unclassified
        );
        reached(&reachability, at);
    }

    let header = named_execution(b"script-async-frame/", &frame.0.to_be_bytes());
    let mut altered = points.clone();
    let absent = slot(VALUE, frame, 1);
    assert_eq!(altered.remove(&absent).unwrap(), [0]);
    assert!(reach(&altered).unresolved.contains(&&header));

    let orphan_slot = slot(SCOPE, ContinuationId(frame.0 + 1), 0);
    let extra_slot = slot(SCOPE, frame, 2);
    let scope_record = [&[1_u8], &orphan.to_bytes()[..]].concat();
    for at in [orphan_slot, extra_slot] {
        assert_eq!(
            candidate(&at, &scope_record).edge,
            Some(PointEdge::Object(orphan))
        );
        let mut altered = points.clone();
        assert!(altered.insert(at.clone(), scope_record.clone()).is_none());
        let result = reach(&altered);
        assert!(result.unresolved.contains(&&at));
        assert!(!result.reached.contains(&&key(1, orphan)));
    }
}

#[test]
fn candidate_classification_defers_before_errors_and_rejects_bad_wire_encodings() {
    let frame = ContinuationId(4);
    let scope = slot(SCOPE, frame, 0);
    let value_zero = slot(VALUE, frame, 0);
    let value_one = slot(VALUE, frame, 1);
    let mut short = scope.clone();
    short.key.pop();
    let mut long = value_zero.clone();
    long.key.push(0);
    for (key, value) in [
        (short, vec![0]),
        (long, vec![0]),
        (slot(SCOPE, ContinuationId(0), 0), vec![0]),
        (slot(SCOPE, frame, u32::MAX), vec![0]),
        (slot(VALUE, frame, u32::MAX), vec![0]),
        (scope.clone(), vec![]),
        (scope.clone(), vec![2]),
        (scope.clone(), vec![1; 8]),
        (value_zero.clone(), vec![1, 0]),
        (value_zero.clone(), vec![255]),
        (value_one, vec![1]),
        (value_zero, vec![5; 131_074]),
    ] {
        let bytes = 1 + key.key.len() as u64 + value.len() as u64;
        for budget in [
            InventoryBudget {
                record_operations: 0,
                logical_bytes: bytes,
            },
            InventoryBudget {
                record_operations: 1,
                logical_bytes: bytes - 1,
            },
        ] {
            let deferred = classify_async_frame_slot(EXACT_MATH_FORMAT, &key, &value, budget);
            assert_eq!(deferred.progress.unwrap(), AsyncFrameSlotProgress::Deferred);
            assert_eq!(deferred.work, InventoryWork::default());
        }
        assert_eq!(
            inspect(&key, &value).progress.unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    for format in [EXACT_MATH_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT] {
        let result = classify_async_frame_slot(
            format,
            &scope,
            &[0],
            InventoryBudget {
                record_operations: 1,
                logical_bytes: 2 + scope.key.len() as u64,
            },
        );
        assert_eq!(
            result.progress.unwrap_err().kind,
            StoreErrorKind::UnsupportedFormat
        );
        assert_eq!(result.work.record_operations, 1);
    }
    let wrong_namespace = PointKey {
        space: Space::Heap,
        key: scope.key,
    };
    let wrong_family = slot(b"script-async-for-in/", frame, 0);
    for key in [wrong_namespace, wrong_family] {
        assert_eq!(
            inspect(&key, &[]).progress.unwrap(),
            AsyncFrameSlotProgress::OtherPoint
        );
    }
}

#[test]
fn candidates_preserve_reference_kinds_and_charge_the_maximum_value_width() {
    use AsyncFrameValueEncoding::{PresentOptional, Required};
    let frame = ContinuationId(4);
    let object = ObjectId::from_bytes(12_u64.to_be_bytes());
    let symbol = pigiron_intrinsic_manifest::symbol("iterator").unwrap();
    for (value, edge) in [
        (Value::Null, None),
        (Value::Object(object), Some(PointEdge::Object(object))),
        (
            Value::Symbol(symbol),
            Some(PointEdge::WellKnownSymbol(symbol)),
        ),
        (
            Value::Native(Native::MapSet),
            Some(PointEdge::Intrinsic(Native::MapSet)),
        ),
        (
            Value::Native(Native::ByteOut {
                identity: object,
                tag: 8,
            }),
            Some(PointEdge::Endowment {
                identity: object,
                tag: 8,
            }),
        ),
        (Value::String(vec![u16::from(b'a'); 65_536]), None),
    ] {
        let bytes = encode_value(&value);
        let required = candidate(&slot(VALUE, frame, 0), &bytes);
        assert_eq!(required.kind, AsyncFrameSlotKind::Value(Required));
        assert_eq!(required.edge, edge);
        let optional = candidate(
            &slot(VALUE, frame, 1),
            &[&[1_u8], bytes.as_slice()].concat(),
        );
        assert_eq!(optional.kind, AsyncFrameSlotKind::Value(PresentOptional));
        assert_eq!(optional.edge, edge);
    }
}

#[test]
fn current_scope_and_values_keep_local_slot_framing_and_profile_edges() {
    use AsyncFrameValueEncoding::{Empty, PresentOptional, Required};

    let frame = ContinuationId(4);
    let scope = ObjectId::from_bytes(12_u64.to_be_bytes());
    let symbol = DynamicSymbolId::new(11).unwrap();
    let symbol_record = encode_value(&Value::DynamicSymbol(symbol));
    let integer_record = encode_value(&Value::BigInt(BigInt::from_payload(&[0, 4]).unwrap()));
    let optional_symbol = [&[1_u8], symbol_record.as_slice()].concat();
    let optional_undefined = [1, 0];
    let scope_record = [&[1_u8], &scope.to_bytes()[..]].concat();
    for format in [
        STRING_FROM_CODE_POINT_FORMAT,
        STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ] {
        for (family, index, record, kind, edge) in [
            (
                SCOPE,
                0,
                scope_record.as_slice(),
                AsyncFrameSlotKind::Scope,
                Some(PointEdge::Object(scope)),
            ),
            (VALUE, 0, &[0][..], AsyncFrameSlotKind::Value(Empty), None),
            (
                VALUE,
                0,
                &[1][..],
                AsyncFrameSlotKind::Value(Required),
                None,
            ),
            (
                VALUE,
                1,
                optional_symbol.as_slice(),
                AsyncFrameSlotKind::Value(PresentOptional),
                Some(PointEdge::DynamicSymbol(symbol)),
            ),
            (
                VALUE,
                2,
                integer_record.as_slice(),
                AsyncFrameSlotKind::Value(Required),
                None,
            ),
            (
                VALUE,
                3,
                optional_undefined.as_slice(),
                AsyncFrameSlotKind::Value(PresentOptional),
                None,
            ),
        ] {
            let key = slot(family, frame, index);
            let expected = AsyncFrameSlotCandidate {
                owner: frame,
                index,
                kind,
                edge,
            };
            let bytes = 1 + key.key.len() + record.len();
            let budget = InventoryBudget {
                record_operations: 1,
                logical_bytes: bytes as u64,
            };
            let short = classify_async_frame_slot(
                format,
                &key,
                record,
                InventoryBudget {
                    logical_bytes: budget.logical_bytes - 1,
                    ..budget
                },
            );
            assert_eq!(short.progress, Ok(AsyncFrameSlotProgress::Deferred));
            assert_eq!(short.work, InventoryWork::default());
            let step = classify_async_frame_slot(format, &key, record, budget);
            assert_eq!(
                step.progress,
                Ok(AsyncFrameSlotProgress::Candidate(expected.clone()))
            );
            assert_eq!(
                step.work,
                InventoryWork {
                    record_operations: 1,
                    logical_bytes: bytes as u64,
                    ..InventoryWork::default()
                }
            );
            assert_eq!(
                classify_projection_point(format, &key, record, bytes),
                Ok(ProjectionClassification::Fact(
                    ProjectionFact::AsyncFrameSlot {
                        candidate: expected,
                        record: record.to_vec(),
                    }
                ))
            );
        }
        let bare_symbol_in_optional = slot(VALUE, frame, 1);
        assert_eq!(
            classify_async_frame_slot(
                format,
                &bare_symbol_in_optional,
                &symbol_record,
                InventoryBudget {
                    record_operations: 1,
                    logical_bytes: u64::MAX,
                }
            )
            .progress
            .unwrap_err()
            .kind,
            StoreErrorKind::Corrupt,
        );
    }
    for record in [optional_symbol, integer_record] {
        assert_eq!(
            inspect(&slot(VALUE, frame, 2), &record)
                .progress
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn exact_point_candidate_is_independent_of_unrelated_store_growth() {
    let scratch = Scratch::new();
    let (reader, [awaited, _, _, _]) = checkpoint(&scratch, allocation::SUSPENDED, &[]);
    let before = inventory(&reader);
    let ReactionAction::Resume(frame) = decode_reaction(&before[&reaction(awaited, 0)])
        .unwrap()
        .on_fulfilled
        .action
    else {
        panic!("expected await reaction");
    };
    let at = slot(SCOPE, frame, 0);
    let fetch = |key: &PointKey| {
        let head = reader.snapshot().unwrap().unwrap();
        let step = reader.inventory_read_point(
            &head,
            key,
            InventoryBudget {
                record_operations: 4,
                logical_bytes: 16 * 1024,
            },
        );
        step.progress.unwrap()
    };
    let InventoryPointProgress::Point(bytes) = fetch(&at) else {
        panic!("expected stored scope slot")
    };
    let small = inspect(&at, &bytes);
    assert_eq!(
        fetch(&slot(SCOPE, frame, 2)),
        InventoryPointProgress::Missing
    );

    let mut group = reader.begin(Some(REVISION)).unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    for _ in 0..1_024 {
        heap.allocate(ObjectKind::Ordinary).unwrap();
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "slot-growth".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    assert!(inventory(&reader).len() >= before.len() + 1_024);
    let InventoryPointProgress::Point(bytes) = fetch(&at) else {
        panic!("expected stored scope slot after unrelated growth")
    };
    let grown = inspect(&at, &bytes);
    assert_eq!(grown.progress.unwrap(), small.progress.unwrap());
    assert_eq!(grown.work, small.work);
}
