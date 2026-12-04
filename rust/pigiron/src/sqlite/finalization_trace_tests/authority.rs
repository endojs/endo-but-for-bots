use super::*;
use crate::{
    heap::{
        encode_value, finalization_cells as cells, promise::endowment_home_key, weak,
        DynamicSymbolId, Native, Value,
    },
    store::{
        finalization_inventory::{local_references, LocalFact, LocalNode},
        Change, PointKey, Space, StoreErrorKind,
    },
    vm::Endowment,
};

fn paired_corruptions(
    script: &str,
    endowments: &[Endowment],
    changes: impl Fn(&[(PointKey, Vec<u8>)]) -> Vec<(Vec<Change>, &'static str)>,
) {
    fn create(group: &mut impl StoreGroup, script: &str, endowments: &[Endowment]) {
        create_finalization_cells_compartment(group, COMPARTMENT, endowments).unwrap();
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
        run(group, script);
    }

    fn points(source: impl InventoryReader) -> Vec<(PointKey, Vec<u8>)> {
        let mut rows = Vec::new();
        let mut after = None;
        loop {
            match source
                .next_point(after.as_ref(), read_grant())
                .outcome
                .unwrap()
            {
                InventoryResult::Point { cursor, value } => {
                    rows.push((cursor.key().clone(), value));
                    after = Some(cursor);
                }
                InventoryResult::Exhausted => return rows,
                InventoryResult::Deferred => panic!("fixture exceeded grant"),
            }
        }
    }

    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    create(&mut a, script, endowments);
    create(&mut b, script, endowments);
    let rows = points(a.finalization_inventory().unwrap());
    assert_eq!(points(b.finalization_inventory().unwrap()), rows);
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [true]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [true]
    );
    publish(a, "intact");
    publish(b, "intact");

    for (edits, reason) in changes(&rows) {
        let mut a = memory.begin(Some("intact")).unwrap();
        let mut b = sqlite.begin(Some("intact")).unwrap();
        a.stage_group(&edits).unwrap();
        b.stage_group(&edits).unwrap();
        for error in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
            assert!(error.diagnostic.contains(reason), "{error}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }

    let a = memory.begin(Some("intact")).unwrap();
    let b = sqlite.begin(Some("intact")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [true]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [true]
    );
}

fn unique_heap_point(points: &[(PointKey, Vec<u8>)], prefix: u8) -> &(PointKey, Vec<u8>) {
    let mut matching = points
        .iter()
        .filter(|(key, _)| key.space == Space::Heap && key.key.first() == Some(&prefix));
    let point = matching.next().expect("fixture point exists");
    assert!(matching.next().is_none(), "fixture point must be unique");
    point
}

#[test]
fn byteout_root_and_held_endpoint_require_exact_operation_enrollment() {
    const CREATE: &str = r#"
        const witness = {};
        const observer = new FinalizationRegistry(() => {});
        observer.register(witness, emit);
    "#;
    paired_corruptions(
        CREATE,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
        |points| {
            let (held_key, value) = unique_heap_point(points, cells::HELD);
            let facts = local_references(held_key, value).unwrap().unwrap();
            let [LocalFact::Held {
                value:
                    LocalNode::ByteOut {
                        authority,
                        operation,
                    },
                ..
            }] = facts.as_slice()
            else {
                panic!("expected a held ByteOut, got {facts:?}");
            };
            assert_eq!(*operation, 7);
            let enrolled = endowment_home_key(*authority, *operation);
            let wrong_value = encode_value(&Value::Native(Native::ByteOut {
                identity: *authority,
                tag: 8,
            }));
            assert_eq!(value.len(), wrong_value.len());
            let reason = "missing exact endowment operation enrollment";

            vec![
                // Preserve the original rooted ByteOut and its enrollment. Only the held
                // Value now names an operation the authority did not enroll.
                (vec![Change::Put(held_key.clone(), wrong_value)], reason),
                // Preserve both references and the Function identity. Replace only its
                // enrollment with a different operation on the same identity and home.
                (
                    vec![
                        Change::Delete(enrolled.clone()),
                        Change::Put(
                            endowment_home_key(*authority, 8),
                            points
                                .iter()
                                .find(|(key, _)| *key == enrolled)
                                .unwrap()
                                .1
                                .clone(),
                        ),
                    ],
                    reason,
                ),
            ]
        },
    );
}

fn dynamic_symbol(points: &[(PointKey, Vec<u8>)], registered: bool) -> DynamicSymbolId {
    points
        .iter()
        .find_map(|(key, record)| {
            local_references(key, record)
                .unwrap()
                .unwrap_or_default()
                .into_iter()
                .find_map(|fact| match fact {
                    LocalFact::SymbolMetadata {
                        id,
                        registered: actual,
                        ..
                    } if actual == registered => Some(id),
                    _ => None,
                })
        })
        .expect("fixture contains this Symbol kind")
}

#[test]
fn enrolled_registered_symbol_cannot_replace_a_fresh_weak_endpoint() {
    const CREATE: &str = r#"
        const fresh = Symbol("same");
        const registered = Symbol.for("same");
        const observer = new FinalizationRegistry(() => {});
        const weak = new WeakMap();
        observer.register(fresh, undefined);
        weak.set(fresh, {});
    "#;
    paired_corruptions(CREATE, &[], |points| {
        let fresh = encode_value(&Value::DynamicSymbol(dynamic_symbol(points, false)));
        let registered = encode_value(&Value::DynamicSymbol(dynamic_symbol(points, true)));
        assert_eq!(fresh.len(), registered.len());

        let (cell, cell_value) = unique_heap_point(points, cells::ACTIVE_CELL);
        let frame = cells::CellFrame::decode(cell_value).unwrap();
        assert_eq!(frame.target, fresh);
        let replacement =
            cells::CellFrame::encode(&registered, frame.token, frame.held_width).unwrap();

        let mut weak_edits = Vec::new();
        for prefix in [weak::MAP_MEMBERSHIP, weak::MAP_VALUE] {
            let (key, value) = unique_heap_point(points, prefix);
            let (owner, key_suffix) = weak::address(&key.key).unwrap();
            assert_eq!(key_suffix, fresh);
            let mut replacement = crate::heap::object_key(owner, prefix);
            replacement.key.extend_from_slice(&registered);
            weak_edits.push(Change::Delete(key.clone()));
            weak_edits.push(Change::Put(replacement, value.clone()));
        }
        let reason = "registered Symbol cannot be a weak endpoint";
        vec![
            (vec![Change::Put(cell.clone(), replacement)], reason),
            (weak_edits, reason),
        ]
    });
}

#[test]
fn registry_callback_must_resolve_to_a_callable_object() {
    const CREATE: &str = r#"
        const witness = {};
        const observer = new FinalizationRegistry(() => {});
        observer.register(witness, undefined);
    "#;
    paired_corruptions(CREATE, &[], |points| {
        let (cell, value) = unique_heap_point(points, cells::ACTIVE_CELL);
        let facts = local_references(cell, value).unwrap().unwrap();
        let [LocalFact::Registration {
            target: LocalNode::Object(witness),
            ..
        }] = facts.as_slice()
        else {
            panic!("expected an ordinary witness object, got {facts:?}");
        };
        let (owner, value) = unique_heap_point(points, cells::OWNER_STATE);
        let (realm, previous) = cells::decode_owner_state(value).unwrap();
        let noncallable = encode_value(&Value::Object(*witness));
        assert_eq!(previous.len(), noncallable.len());
        let changed = cells::encode_owner_state(realm, &noncallable).unwrap();
        vec![(
            vec![Change::Put(owner.clone(), changed)],
            "finalization registry callback is not callable",
        )]
    });
}
