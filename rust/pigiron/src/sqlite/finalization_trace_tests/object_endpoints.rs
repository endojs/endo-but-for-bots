use super::*;
use crate::{
    heap::{object_key, ObjectId, OBJECT_ALLOCATION_KEY},
    store::{
        finalization_inventory::{local_references, LocalFact, LocalNode},
        Change, PointKey, Space, StoreErrorKind,
    },
};

fn target(source: impl InventoryReader) -> ObjectId {
    let mut previous = None;
    loop {
        let step = source.next_point(previous.as_ref(), read_grant());
        let InventoryResult::Point { cursor, value } = step.outcome.unwrap() else {
            panic!("fixture must contain a registration");
        };
        if let Some(id) = local_references(cursor.key(), &value)
            .unwrap()
            .unwrap_or_default()
            .iter()
            .find_map(|fact| match fact {
                LocalFact::Registration {
                    target: LocalNode::Object(id),
                    ..
                } => Some(*id),
                _ => None,
            })
        {
            return id;
        }
        previous = Some(cursor);
    }
}

#[test]
fn trace_rejects_unmarked_object_endpoint_without_header_or_issuance() {
    const CREATE: &str = r#"
        const observer = new FinalizationRegistry(() => {});
        observer.register({}, undefined);
    "#;
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, "void 0;");
    seed(&mut b, CREATE, "void 0;");
    let object = target(a.finalization_inventory().unwrap());
    assert_eq!(target(b.finalization_inventory().unwrap()), object);
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [false]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [false]
    );
    let frontier = PointKey {
        space: Space::Allocation,
        key: OBJECT_ALLOCATION_KEY.to_vec(),
    };
    let issued = u64::from_be_bytes(object.to_bytes());
    let expected_frontier = Some(issued.to_be_bytes().to_vec());
    assert_eq!(
        a.read(std::slice::from_ref(&frontier)).unwrap(),
        [expected_frontier.clone()]
    );
    assert_eq!(
        b.read(std::slice::from_ref(&frontier)).unwrap(),
        [expected_frontier]
    );
    publish(a, "intact");
    publish(b, "intact");

    let header = object_key(object, 1);
    for (change, reason) in [
        (Change::Delete(header), "missing guest object header"),
        (
            Change::Put(frontier, (issued - 1).to_be_bytes().to_vec()),
            "guest object outside allocation frontier",
        ),
    ] {
        let mut a = mem.begin(Some("intact")).unwrap();
        let mut b = sql.begin(Some("intact")).unwrap();
        a.stage_group(std::slice::from_ref(&change)).unwrap();
        b.stage_group(&[change]).unwrap();
        for err in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(err.kind, StoreErrorKind::Corrupt);
            assert!(err.diagnostic.contains(reason), "{err}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}
