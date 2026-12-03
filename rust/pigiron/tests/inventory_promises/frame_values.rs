use super::{checkpoint, encode_value, execution, inventory, key, reach, reached, unreached};
use super::{PointKey, Points, Scratch, Space, Value, REVISION};
use pigiron::{
    heap::{Heap, Native, ObjectKind},
    sqlite::SqliteStore,
    store::{NextHead, Publication, OBJECT_METHODS_FORMAT},
};

const FRAME: &[u8] = b"script-async-frame/";

fn only_execution_point<'a>(points: &'a Points, prefix: &[u8]) -> &'a PointKey {
    let mut matching = points
        .keys()
        .filter(|point| point.space == Space::Execution && point.key.starts_with(prefix));
    let point = matching
        .next()
        .expect("expected a matching execution point");
    assert!(matching.next().is_none(), "expected exactly one {point:?}");
    point
}

#[test]
fn async_arrow_frame_rejects_a_substituted_receiver() {
    let scratch = Scratch::new();
    let (store, [_, receiver, witness]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function () {
            const receiver = {
                start() {
                    return (async () => {
                        await new Promise(function () {});
                        return this;
                    })();
                }
            };
            return [receiver.start(), receiver, { unrelated: true }];
        })();
        "#,
        &[0],
    );
    let points = inventory(&store);
    let header = only_execution_point(&points, FRAME);
    let frame_id = &header.key[FRAME.len()..];
    let slot = execution([b"script-async-value/".as_slice(), frame_id, &[0; 4]].concat());
    assert_eq!(points[&slot], encode_value(&Value::Object(receiver)));
    let witness_key = key(1, witness);
    let result = reach(&points);
    reached(&result, header.clone());
    reached(&result, slot.clone());
    reached(&result, key(1, receiver));
    unreached(&points, &result, witness_key.clone());

    let mut changed = points.clone();
    changed.insert(slot.clone(), encode_value(&Value::Object(witness)));
    let result = reach(&changed);
    assert!(result.unresolved.contains(&header));
    assert!(result.reached.contains(&&slot));
    assert!(result.unresolved.contains(&&slot));
    unreached(&changed, &result, witness_key);
}

#[test]
fn spread_receiver_rejects_an_endowment_with_an_invalid_home() {
    let scratch = Scratch::new();
    let (store, [_]) = checkpoint(
        &scratch,
        r#"
        'use strict';
        (function () {
            const gate = new Promise(function () {});
            async function work() {
                const receiver = { sum(x, y) { return x + y; } };
                return receiver.sum(...[11], await gate);
            }
            return [work()];
        })();
        "#,
        &[0],
    );
    let mut group = store.begin(Some(REVISION)).unwrap();
    let witness = Heap::for_initialization(&mut group)
        .allocate(ObjectKind::Function)
        .unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "endowment-witness".into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_),
    ));
    drop(store);
    let store = SqliteStore::open(scratch.0.join("store.sqlite")).unwrap();
    let points = inventory(&store);
    let header = only_execution_point(&points, FRAME);
    let builder = only_execution_point(&points, b"script-spread-builder/");
    let receiver = only_execution_point(&points, b"script-spread-receiver/");
    let witness_key = key(1, witness);
    let result = reach(&points);
    reached(&result, header.clone());
    reached(&result, builder.clone());
    reached(&result, receiver.clone());
    unreached(&points, &result, witness_key.clone());

    let mut changed = points.clone();
    let tag = 37_u32;
    let endowment = encode_value(&Value::Native(Native::ByteOut {
        identity: witness,
        tag,
    }));
    let old_value = changed.insert(receiver.clone(), endowment.clone()).unwrap();
    let count = &mut changed.get_mut(builder).unwrap()[26..30];
    let old_count = u32::from_be_bytes(count.try_into().unwrap());
    let new_count = old_count - old_value.len() as u32 + endowment.len() as u32;
    count.copy_from_slice(&new_count.to_be_bytes());
    let authority = execution(
        [
            b"script-endowment-home/".as_slice(),
            &witness.to_bytes(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    );
    assert!(changed
        .insert(authority.clone(), 1_u64.to_be_bytes().to_vec())
        .is_none());
    let result = reach(&changed);
    reached(&result, header.clone());
    reached(&result, receiver.clone());
    reached(&result, authority.clone());
    reached(&result, witness_key.clone());

    changed.insert(authority, u64::MAX.to_be_bytes().to_vec());
    let result = reach(&changed);
    assert!(result.unresolved.contains(&header));
    assert!(result.unresolved.contains(&builder));
    assert!(result.reached.contains(&receiver));
    assert!(result.unresolved.contains(&receiver));
    unreached(&changed, &result, witness_key);
}
