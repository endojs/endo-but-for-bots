use super::*;
use pigiron::{
    heap::{
        projection::{
            targets::{
                ProjectionObligation, ProjectionObligationRole as Role,
                ProjectionObligationStatus as Status,
            },
            ProjectionDescriptorKind, ProjectionEdge, ProjectionFact, ProjectionPropertyKey,
        },
        DynamicSymbolId, Native,
    },
    sqlite::projection::{verify_point, ProjectionCoverageGap, ProjectionVerificationProgress},
};

const OBJECTS: &str = r#"
    const token = Symbol("identical"), second = Symbol("identical");
    const bytes = new Uint8Array(5);
    const obj = {token, second, bytes, code: String.fromCodePoint, re: /xyz/};
    const getter = function () { return bytes; };
    const setter = function (value) { bytes[0] = value; };
    Object.defineProperty(obj, token, {get: getter, set: setter});
    Object.defineProperty(obj, "distinct", {get: getter, set: setter});
    Object.defineProperty(obj, "repeated", {get: getter, set: getter});
    obj[second] = true;
    bytes.holder = obj;
    globalThis.kept = obj;
    var settle;
    const gate = new Promise(resolve => { settle = resolve; });
    function accept(first, next) { kept.same = first === kept.token && next === 49; }
    async function suspended() { accept(kept.token, await gate); }
    suspended();
    obj;
"#;
const RESOLVE: &str = "settle(49); true;";
const RECHECK: &str = r#"
    kept[kept.token] = 77;
    kept[kept.token][0] === 77 && kept[kept.second] === true &&
       kept.bytes.holder === kept && kept.re.test("xyz") &&
       kept.code(0x1f600).length === 2 && kept.same === true;
"#;
const VERIFY_GRANT: InventoryBudget = InventoryBudget {
    record_operations: 128,
    logical_bytes: 1024 * 1024,
};

fn string_key(id: ObjectId, name: &str) -> PointKey {
    let suffix = name
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    heap_point(2, id, &suffix)
}

fn inspect(
    db: &SqliteStore,
    head: &Head,
    key: &PointKey,
) -> (
    ProjectionFact,
    Vec<(ProjectionObligation, Status)>,
    Vec<ProjectionCoverageGap>,
) {
    let step = verify_point(db, head, key, VERIFY_GRANT);
    assert!(
        step.work.record_operations <= VERIFY_GRANT.record_operations
            && step.work.logical_bytes <= VERIFY_GRANT.logical_bytes
    );
    assert_eq!(step.work.fullscan_steps, 0);
    let ProjectionVerificationProgress::Point {
        fact,
        outcomes,
        coverage_gaps,
    } = step.progress.unwrap()
    else {
        panic!("missing fixture point {key:?}")
    };
    (fact, outcomes, coverage_gaps)
}

fn require(object: ObjectId, role: Role) -> (ProjectionObligation, Status) {
    (
        ProjectionObligation {
            role,
            target: ProjectionEdge::Object(object),
        },
        Status::HeaderPresent,
    )
}

#[test]
fn current_guest_symbols_intrinsics_and_exotic_owners_verify_after_reopen() {
    for enrolled in [false, true] {
        let fixture = cold::Fixture::new();
        let path = fixture.path();
        let db = SqliteStore::open(&path).unwrap();
        let mut init = db.begin(None).unwrap();
        if enrolled {
            initialize_consumer_for_profile(&mut init, LINEAGE, PROFILE).unwrap();
        }
        create_string_from_code_point_compartment(&mut init, 1, &[]).unwrap();
        for src in [OBJECTS, RESOLVE, RECHECK] {
            let code = compile_artifact_for_profile(src, PROFILE).unwrap();
            install_for_profile(&mut init, 1, &code, PROFILE).unwrap();
        }
        let obj = must_object(guest(&mut init, OBJECTS));
        let mut heap = Heap::for_initialization(&mut init);
        let mut get = |s: &str| {
            heap.get_property(obj, &s.encode_utf16().collect::<Vec<_>>())
                .unwrap()
        };
        let symbol = |v| match v {
            Value::DynamicSymbol(symbol) => symbol,
            _ => panic!("expected guest Symbol"),
        };
        let token = symbol(get("token"));
        let second = symbol(get("second"));
        assert_ne!(token, second);
        let bytes = must_object(get("bytes"));
        let regexp = must_object(get("re"));
        let Value::Native(native) = get("code") else {
            panic!("expected static callable")
        };
        heap.set_root("verified-current", &Value::Object(obj))
            .unwrap();
        let head = publish(&db, init, "r1");
        drop(db);
        let db = SqliteStore::open(&path).unwrap();
        assert_eq!(db.snapshot().unwrap().unwrap(), head);

        let (fact, results, gaps) = inspect(&db, &head, &named_root("verified-current"));
        assert_eq!(
            fact,
            ProjectionFact::NamedRoot {
                name: "verified-current".into(),
                edges: vec![ProjectionEdge::Object(obj)]
            }
        );
        assert_eq!(results, vec![require(obj, Role::RootValue)]);
        assert!(gaps.is_empty());

        for (owner, name, target) in [(bytes, "holder", obj), (obj, "re", regexp)] {
            let (_, results, gaps) = inspect(&db, &head, &string_key(owner, name));
            assert_eq!(
                results,
                vec![
                    require(owner, Role::DescriptorOwner),
                    require(target, Role::DescriptorValue)
                ]
            );
            assert_eq!(gaps, vec![ProjectionCoverageGap::OwnKeyIndex]);
        }
        check_intrinsic(&db, &head, obj, native);
        check_symbol(&db, &head, obj, token, true);
        check_symbol(&db, &head, obj, second, false);
        check_shared_validation(&db, &head, obj);

        check_parked_symbol(&db, &head, &path, token);
        let mut resumed = foreground(&db, &head, enrolled);
        assert_eq!(guest(&mut resumed, RESOLVE), Value::Bool(true));
        assert_eq!(guest(&mut resumed, RECHECK), Value::Bool(true));
        resumed.discard().unwrap();
        assert_eq!(db.snapshot().unwrap().unwrap(), head);
    }
}

fn check_shared_validation(db: &SqliteStore, head: &Head, owner: ObjectId) {
    for (name, repeated) in [("distinct", false), ("repeated", true)] {
        let key = string_key(owner, name);
        let source = db.read_committed_point(head, &key, VERIFY_GRANT);
        let InventoryPointProgress::Point(value) = source.progress.unwrap() else {
            panic!("missing accessor {name}");
        };
        let step = verify_point(db, head, &key, VERIFY_GRANT);
        let progress = step.progress.unwrap();
        let ProjectionVerificationProgress::Point { outcomes, .. } = &progress else {
            panic!("failed verification of {name}");
        };
        let [owner_check, (getter, get_status), (setter, set_status)] = outcomes.as_slice() else {
            panic!("wrong role count for {name}");
        };
        assert_eq!(*owner_check, require(owner, Role::DescriptorOwner));
        assert_eq!(
            (getter.role, *get_status),
            (Role::Getter, Status::HeaderPresent)
        );
        assert_eq!(
            (setter.role, *set_status),
            (Role::Setter, Status::HeaderPresent)
        );
        assert_eq!(getter.target == setter.target, repeated);

        let mut bytes = source.work.logical_bytes + (1 + key.key.len() + value.len()) as u64;
        for (obligation, _) in outcomes {
            let target = obligation.header_key().unwrap();
            let header = db.read(head, std::slice::from_ref(&target)).unwrap();
            let width = header[0].as_ref().unwrap().len();
            // An exact point probe and decode for each role, even for equal targets.
            bytes += (9 + target.key.len() + width + 1 + target.key.len() + width) as u64;
        }
        let exact = InventoryBudget {
            record_operations: source.work.record_operations + 1 + 2 * outcomes.len() as u64,
            logical_bytes: bytes,
        };
        assert_eq!(step.work.record_operations, exact.record_operations);
        assert_eq!(step.work.logical_bytes, exact.logical_bytes);
        assert_eq!(
            step.work.schema_fullscan_steps,
            source.work.schema_fullscan_steps
        );
        assert_eq!(step.work.fullscan_steps, 0);
        assert_eq!(
            verify_point(db, head, &key, exact).progress.unwrap(),
            progress
        );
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
            let deferred = verify_point(db, head, &key, short);
            assert_eq!(
                deferred.progress.unwrap(),
                ProjectionVerificationProgress::Deferred
            );
            assert!(deferred.work.record_operations <= short.record_operations);
            assert!(deferred.work.logical_bytes <= short.logical_bytes);
        }
    }
}

fn check_intrinsic(db: &SqliteStore, head: &Head, obj: ObjectId, native: Native) {
    let (_, results, gaps) = inspect(db, head, &string_key(obj, "code"));
    assert_eq!(
        results,
        vec![
            require(obj, Role::DescriptorOwner),
            (
                ProjectionObligation {
                    role: Role::DescriptorValue,
                    target: ProjectionEdge::Intrinsic(native)
                },
                Status::IntrinsicValid
            )
        ]
    );
    assert_eq!(gaps, vec![ProjectionCoverageGap::OwnKeyIndex]);
}

fn check_symbol(
    db: &SqliteStore,
    head: &Head,
    obj: ObjectId,
    symbol: DynamicSymbolId,
    accessor: bool,
) {
    let key = heap_point(0x17, obj, &symbol.to_bytes());
    let (fact, results, gaps) = inspect(db, head, &key);
    let ProjectionFact::Property { key, kind, .. } = fact else {
        panic!("expected own descriptor")
    };
    assert_eq!(key, ProjectionPropertyKey::DynamicSymbol(symbol));
    assert_eq!(gaps, vec![ProjectionCoverageGap::OwnKeyIndex]);
    assert_eq!(results[0], require(obj, Role::DescriptorOwner));
    if accessor {
        assert_eq!(
            kind,
            ProjectionDescriptorKind::Accessor {
                getter: true,
                setter: true
            }
        );
        let [(get, gs), (set, ss)] = &results[1..3] else {
            unreachable!()
        };
        assert_eq!((get.role, *gs), (Role::Getter, Status::HeaderPresent));
        assert_eq!((set.role, *ss), (Role::Setter, Status::HeaderPresent));
        assert_ne!(get.target, set.target);
    } else {
        assert_eq!(kind, ProjectionDescriptorKind::Data);
    }
    assert_eq!(results.len(), if accessor { 4 } else { 2 });
    let (obligation, status) = results.last().unwrap();
    assert_eq!(obligation.role, Role::DescriptorSymbolKey);
    assert_eq!(obligation.target, ProjectionEdge::DynamicSymbol(symbol));
    assert_eq!(*status, Status::GuestSymbolMetadataPresent);
}

fn check_parked_symbol(db: &SqliteStore, head: &Head, path: &Path, token: DynamicSymbolId) {
    // Enumerate only in the fixture to locate the operand of the suspended call.
    // Verification itself receives one exact key and a fresh work allowance.
    let raw = Connection::open(path).unwrap();
    let prefix = b"script-async-value/";
    let mut query = raw
        .prepare("SELECT key FROM pigiron_record WHERE space = ?1 AND substr(key, 1, ?2) = ?3")
        .unwrap();
    let keys = query
        .query_map(
            params![Space::Execution as u8, prefix.len(), prefix],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .unwrap();
    let mut found = false;
    for key in keys {
        let point = PointKey {
            space: Space::Execution,
            key: key.unwrap(),
        };
        let (fact, outcomes, gaps) = inspect(db, head, &point);
        assert!(matches!(fact, ProjectionFact::AsyncFrameSlot { .. }));
        assert!(gaps.contains(&ProjectionCoverageGap::AsyncFrameSlot));
        found |= outcomes.into_iter().any(|(obligation, status)| {
            obligation.role == Role::AsyncValue
                && obligation.target == ProjectionEdge::DynamicSymbol(token)
                && status == Status::GuestSymbolMetadataPresent
        });
    }
    assert!(
        found,
        "missing suspended call operand with the original guest Symbol"
    );
}
