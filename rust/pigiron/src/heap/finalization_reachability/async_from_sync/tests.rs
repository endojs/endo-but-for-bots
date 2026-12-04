use crate::{
    heap::{
        async_generators::HANDLER_TAG, finalization_reachability::promise_relationships, Heap,
        Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind, StoreGroup,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

use super::{
    joined::{Image, Joined, Key},
    *,
};

type Rows = Vec<(PointKey, Vec<u8>)>;

fn object(group: &mut impl StoreGroup, global: ObjectId, name: &str) -> ObjectId {
    let key: Vec<_> = name.encode_utf16().collect();
    let Value::Object(id) = Heap::new(group).get_property(global, &key).unwrap() else {
        panic!("missing guest object {name}");
    };
    id
}

fn guest_rows() -> (Rows, ObjectId, ObjectId) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        globalThis.waiting = new Promise(() => {});
        globalThis.iterator = {
            [Symbol.iterator]() { return this; },
            next() { return { done: false, value: waiting }; },
            return() { return { done: true }; }
        };
        const finished = {
            [Symbol.iterator]() { return this; },
            next() { return { done: true, value: waiting }; }
        };
        async function walk(source) { for await (const value of source) {} }
        walk(iterator);
        walk(finished);
        async function* generator() {}
        const g = generator();
        g.return(waiting);
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let progress = run_delivery(&mut group, 0, script, 250_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    let global = compartment_global(&mut group, 0).unwrap().unwrap();
    let waiting = object(&mut group, global, "waiting");
    let iterator = object(&mut group, global, "iterator");

    let source = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut rows = Vec::new();
    loop {
        match source.next_point(after.as_ref(), budget).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                rows.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return (rows, waiting, iterator),
            InventoryResult::Deferred => panic!("guest fixture should fit allowance"),
        }
    }
}

fn promise_image(rows: &Rows) -> promise_relationships::Image {
    let mut promises = promise_relationships::Image::default();
    for (key, record) in rows {
        if key.space == Space::Heap
            && key.key.starts_with(&[1])
            && matches!(record.as_slice(), [OBJECT_TAG | HANDLER_TAG])
        {
            continue;
        }
        promises.observe(key, record).unwrap();
    }
    promises
}

fn accept(image: &mut Image, promises: &promise_relationships::Image) {
    let mut after = None;
    while let Some(key) = promises.next_key(after) {
        if let promise_relationships::Joined::NeedsInternalHandlers {
            promise,
            index,
            fulfilled,
            rejected,
        } = promises.verify(key).unwrap()
        {
            image
                .accept_internal_handlers(promise, index, fulfilled, rejected)
                .unwrap();
        }
        after = Some(key);
    }
}

#[test]
fn guest_sync_adaptors_join_result_and_close_captures_but_defer_generator_drains() {
    let (rows, waiting, iterator) = guest_rows();
    let promises = promise_image(&rows);
    let mut image = Image::default();
    for (key, value) in &rows {
        image.observe(key, value).unwrap();
    }
    accept(&mut image, &promises);
    let mut after = None;
    let mut result = 0;
    let mut done = 0;
    let mut close = 0;
    let mut adapters = 0;
    let mut drains = 0;
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|earlier| earlier < key));
        match image.verify(key, &promises).unwrap() {
            Joined::Handler {
                promise,
                home,
                result: capability,
                done: finished,
                close_iterator,
                ..
            } => {
                assert_eq!(promise.to_be_bytes(), waiting.to_bytes());
                assert_eq!(home, 0);
                assert_ne!(capability, 0);
                match (finished, close_iterator) {
                    (Some(false), None) => result += 1,
                    (Some(true), None) => done += 1,
                    (None, Some(Identity::Object(captured))) => {
                        assert_eq!(captured, iterator);
                        close += 1;
                    }
                    _ => panic!("unexpected handler role"),
                }
            }
            Joined::NeedsAsyncSlot {
                iterator: target,
                next,
                ..
            } => {
                assert!(matches!(target, Identity::Object(_)));
                assert!(matches!(next, Some(Identity::Object(_))));
                adapters += 1;
            }
            Joined::NeedsAsyncGeneratorDrain {
                promise,
                fulfilled,
                rejected,
                ..
            } => {
                assert_eq!(promise.to_be_bytes(), waiting.to_bytes());
                assert_eq!(fulfilled.result, None);
                assert_eq!(rejected.result, None);
                drains += 1;
            }
            Joined::NoEdges => {}
        }
        after = Some(key);
    }
    assert_eq!((result, done, close, adapters, drains), (1, 1, 1, 2, 1));
}

#[test]
fn missing_capture_and_wrong_home_fail_the_join() {
    let (rows, _, _) = guest_rows();
    let promises = promise_image(&rows);
    let (capture, owner) = rows
        .iter()
        .find_map(|(key, record)| match decode_point(key, record).unwrap() {
            Some(Role::HandlerCapture { owner, .. }) => Some((key.clone(), owner)),
            _ => None,
        })
        .unwrap();
    let mut missing = Image::default();
    let mut wrong_home = Image::default();
    let mut wrong_index = Image::default();
    for (key, value) in &rows {
        if key == &capture {
            let mut bytes = value.clone();
            bytes[1..9].copy_from_slice(&1u64.to_be_bytes());
            wrong_home.observe(key, &bytes).unwrap();
            bytes.clone_from(value);
            bytes[26..34].copy_from_slice(&31u64.to_be_bytes());
            wrong_index.observe(key, &bytes).unwrap();
        } else {
            missing.observe(key, value).unwrap();
            wrong_home.observe(key, value).unwrap();
            wrong_index.observe(key, value).unwrap();
        }
    }
    for mut image in [missing, wrong_home, wrong_index] {
        accept(&mut image, &promises);
        assert_eq!(
            image
                .verify(Key::Handler(owner), &promises)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn malformed_private_brands_and_runnable_captures_fail_locally() {
    let (rows, _, _) = guest_rows();
    let (key, stored) = rows
        .iter()
        .find(|(key, _)| key.space == Space::Execution && key.key.starts_with(PREFIX))
        .unwrap();
    let mut runnable = stored.clone();
    runnable[17] = 1;
    runnable[18..26].fill(0);
    let owner = ObjectId::read(&key.key[PREFIX.len()..]).unwrap();
    for (point, bytes) in [
        (key.clone(), runnable),
        (crate::heap::object_key(owner, 1), vec![OBJECT_TAG, 0]),
        (
            crate::heap::object_key(ObjectId::from_bytes(INTERNAL_CALLABLE_BIT.to_be_bytes()), 1),
            vec![OBJECT_TAG],
        ),
    ] {
        assert_eq!(
            decode_point(&point, &bytes).err().unwrap().kind,
            StoreErrorKind::Corrupt
        );
    }
    assert!(
        decode_point(&crate::heap::object_key(owner, 1), &[HANDLER_TAG])
            .unwrap()
            .is_none()
    );
}
