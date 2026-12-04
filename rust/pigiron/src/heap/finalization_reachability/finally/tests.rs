use super::*;
use crate::{
    heap::{
        compartment, encode_value, object_key, promise, promise_finally, Heap, Native, Object,
        Value,
    },
    store::StoreErrorKind,
    vm::global_identity_key,
};

use super::super::{authority, promise_relationships, Identity, PROFILE};

type Record = (PointKey, Vec<u8>);

fn id(number: u64) -> ObjectId {
    ObjectId::from_bytes(number.to_be_bytes())
}

fn value(number: u64, value: Value) -> Record {
    (promise::value_key(ValueId(number)), encode_value(&value))
}

fn slots(owner: ObjectId, tag: u8, home: u64, values: &[u64]) -> Record {
    let mut body = vec![tag];
    body.extend(home.to_be_bytes());
    for id in values {
        body.extend(id.to_be_bytes());
    }
    (promise_finally::finally_key(owner), body)
}

fn header(owner: ObjectId, object: Object) -> Record {
    (object_key(owner, 1), object.encode())
}

fn fixture() -> Vec<Record> {
    vec![
        (
            PointKey {
                space: Space::Allocation,
                key: promise::ALLOCATION_KEY.to_vec(),
            },
            4u64.to_be_bytes().to_vec(),
        ),
        (compartment::compartment_key(0), id(1).to_bytes().to_vec()),
        (global_identity_key(id(1)), vec![1]),
        header(id(1), Object::Ordinary),
        header(id(2), Object::PromiseFinallyFunction),
        slots(id(2), 1, 0, &[3, 4]),
        value(3, Value::Native(Native::PromiseThen)),
        value(4, Value::Native(Native::Promise)),
    ]
}

#[derive(Default)]
struct Images {
    finally: Image,
    authority: authority::Image,
    promises: promise_relationships::Image,
}

impl Images {
    fn observe(&mut self, key: &PointKey, record: &[u8]) {
        self.finally.observe(key, record).unwrap();
        self.authority.observe(key, record).unwrap();
        self.promises.observe(key, record).unwrap();
    }

    fn verify(&self, owner: ObjectId) -> Result<Capture, StoreError> {
        self.finally.verify(owner, &self.authority, |id, usage| {
            self.promises
                .require_capture_value(id, usage == CaptureUse::Callable)
        })
    }
}

fn images(records: &[(PointKey, Vec<u8>)]) -> Images {
    let mut images = Images::default();
    for (key, record) in records {
        images.observe(key, record);
    }
    images
}

fn assert_corrupt<T: core::fmt::Debug>(result: Result<T, StoreError>, reason: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains(reason), "{}", error.diagnostic);
}

#[test]
fn local_codec_preserves_four_capture_tags_and_rejects_invalid_shapes() {
    let owner = id(9);
    for (tag, kind, values) in [
        (
            0,
            CaptureKind::Wrapper {
                reject: false,
                callback: ValueId(1),
                constructor: ValueId(2),
            },
            vec![1, 2],
        ),
        (
            1,
            CaptureKind::Wrapper {
                reject: true,
                callback: ValueId(1),
                constructor: ValueId(2),
            },
            vec![1, 2],
        ),
        (
            2,
            CaptureKind::Continuation {
                reject: false,
                original: ValueId(3),
            },
            vec![3],
        ),
        (
            3,
            CaptureKind::Continuation {
                reject: true,
                original: ValueId(3),
            },
            vec![3],
        ),
    ] {
        let (key, body) = slots(owner, tag, u64::MAX, &values);
        assert_eq!(
            decode_point(&key, &body).unwrap(),
            Some(Capture {
                owner,
                home: u64::MAX,
                kind
            }),
        );
        assert_corrupt(
            decode_point(&key, &body[..body.len() - 1]),
            "invalid Promise finally",
        );
        let mut surplus = body;
        surplus.push(0);
        assert_corrupt(decode_point(&key, &surplus), "invalid Promise finally");
    }
    for (key, body) in [
        slots(owner, 4, 0, &[1]),
        slots(owner, 0, 0, &[0, 1]),
        slots(owner, 1, 0, &[1, 0]),
        slots(owner, 3, 0, &[0]),
        slots(id(0), 0, 0, &[1, 2]),
    ] {
        assert_eq!(
            decode_point(&key, &body).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
    let mut wrong = slots(owner, 0, 0, &[1, 2]);
    wrong.0.space = Space::Root;
    assert_eq!(decode_point(&wrong.0, &wrong.1).unwrap(), None);
    for tag in [
        crate::heap::async_from_sync::OBJECT_TAG,
        crate::heap::async_generators::HANDLER_TAG,
    ] {
        let key = object_key(owner, 1);
        assert!(!Image::default().observe(&key, &[tag]).unwrap());
    }
}

#[test]
fn bounded_join_requires_owner_home_and_exact_capsule_roles_in_both_directions() {
    let original = fixture();
    let valid = images(&original);
    assert_eq!(valid.finally.next_key(None), Some(id(2)));
    assert_eq!(valid.finally.next_key(Some(id(2))), None);
    assert_eq!(
        valid.verify(id(2)).unwrap(),
        Capture {
            owner: id(2),
            home: 0,
            kind: CaptureKind::Wrapper {
                reject: true,
                callback: ValueId(3),
                constructor: ValueId(4)
            },
        },
    );
    for (missing, reason) in [
        (1, "missing compartment global"),
        (2, "missing compartment global identity marker"),
        (4, "owner header or capture"),
        (5, "owner header or capture"),
        (6, "missing stored Promise value"),
        (7, "missing stored Promise value"),
    ] {
        let mut records = original.clone();
        records.remove(missing);
        let broken = images(&records);
        assert_eq!(broken.finally.next_key(None), Some(id(2)));
        assert_corrupt(broken.verify(id(2)), reason);
    }
    for (index, record, reason) in [
        (
            4,
            header(id(2), Object::Function),
            "owner header or capture",
        ),
        (
            6,
            value(3, Value::Native(Native::PromisePrototype)),
            "not callable",
        ),
        (6, value(3, Value::Null), "not callable"),
        (
            7,
            value(4, Value::Native(Native::PromiseThen)),
            "not constructible",
        ),
    ] {
        let mut records = original.clone();
        records[index] = record;
        assert_corrupt(images(&records).verify(id(2)), reason);
    }

    let mut image = valid.finally;
    for (key, record) in [&original[4], &original[5]] {
        assert_corrupt(image.observe(key, record), "duplicate Promise finally");
    }
}

#[test]
fn constructible_object_and_byteout_captures_obey_distinct_roles() {
    let authority = id(7);
    let constructor = id(8);
    let byte_out = Value::Native(Native::ByteOut {
        identity: authority,
        tag: u32::MAX,
    });
    let mut records = fixture();
    records[6] = value(3, byte_out.clone());
    records[7] = value(4, Value::Object(constructor));
    records.push(header(authority, Object::Function));
    records.push(header(
        constructor,
        Object::BoundFunction {
            constructible: true,
        },
    ));
    records.push((
        promise::endowment_home_key(authority, u32::MAX),
        0u64.to_be_bytes().to_vec(),
    ));
    assert!(images(&records).verify(id(2)).is_ok());
    records[9] = header(
        constructor,
        Object::BoundFunction {
            constructible: false,
        },
    );
    assert_corrupt(images(&records).verify(id(2)), "not constructible");
    records[9] = header(constructor, Object::Function);
    assert_corrupt(images(&records).verify(id(2)), "not constructible");
    records.push((object_key(constructor, compartment::CONSTRUCTOR), vec![1]));
    assert!(images(&records).verify(id(2)).is_ok());
    records[7] = value(4, byte_out);
    assert_corrupt(images(&records).verify(id(2)), "not constructible");
    records.remove(10);
    assert_corrupt(
        images(&records).verify(id(2)),
        "missing stored Promise endowment",
    );
}

#[test]
fn guest_finally_wrappers_and_continuations_keep_their_exact_capture_paths() {
    use crate::{
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{
            finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
            MemoryStore, Store, StoreGroup,
        },
        vm::{
            compartment_global, create_finalization_cells_compartment, run_delivery,
            DeliveryProgress,
        },
    };
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        function makeCallback() {
            let cleanup = Promise.resolve();
            Object.defineProperty(cleanup, 'then', {value: function (continuation) {
                return continuation;
            }});
            return function () { return cleanup; };
        }
        (function () {
            let yes, no;
            const receiver = {then: function (fulfill, reject) { yes = fulfill; no = reject; }};
            Promise.prototype.finally.call(receiver, makeCallback());
            let success = yes({});
            no(Symbol());
            globalThis.selected = [yes, success];
        })();
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    fn object(group: &mut impl StoreGroup, owner: ObjectId, name: &str) -> ObjectId {
        let Value::Object(id) = Heap::new(group)
            .get_property(owner, &name.encode_utf16().collect::<Vec<_>>())
            .unwrap()
        else {
            panic!("expected object for {name}");
        };
        id
    }
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let selected = object(&mut group, global, "selected");
    let wrapper = object(&mut group, selected, "0");
    let continuation = object(&mut group, selected, "1");

    let inventory = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 262_144,
    };
    let mut after = None;
    let mut images = Images::default();
    loop {
        match inventory
            .next_point(after.as_ref(), budget)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                images.observe(cursor.key(), &value);
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("budget should advance"),
        }
    }

    let mut after = None;
    let mut verified = Vec::new();
    while let Some(owner) = images.finally.next_key(after) {
        verified.push(images.verify(owner).unwrap());
        after = Some(owner);
    }
    assert_eq!(verified.len(), 4);
    assert!(verified.iter().all(|capture| capture.home == 1));
    let CaptureKind::Wrapper {
        reject: false,
        callback,
        constructor,
    } = images.verify(wrapper).unwrap().kind
    else {
        panic!("expected selected fulfillment wrapper");
    };
    assert!(matches!(
        images
            .promises
            .require_capture_value(callback.0, true)
            .unwrap(),
        Some(Identity::Object(_)),
    ));
    let promise = Identity::Intrinsic(PROFILE.manifest().intrinsic("Promise").unwrap());
    assert_eq!(
        images
            .promises
            .require_capture_value(constructor.0, false)
            .unwrap(),
        Some(promise),
    );
    let CaptureKind::Continuation {
        reject: false,
        original,
    } = images.verify(continuation).unwrap().kind
    else {
        panic!("expected selected fulfillment continuation");
    };
    assert!(matches!(
        images
            .promises
            .require_capture_value(original.0, false)
            .unwrap(),
        Some(Identity::Object(_)),
    ));
    let CaptureKind::Continuation {
        original: rejection,
        ..
    } = verified
        .iter()
        .find(|capture| matches!(capture.kind, CaptureKind::Continuation { reject: true, .. }))
        .unwrap()
        .kind
    else {
        unreachable!()
    };
    assert_ne!(original, rejection);
    assert!(matches!(
        images
            .promises
            .require_capture_value(rejection.0, false)
            .unwrap(),
        Some(Identity::DynamicSymbol(_)),
    ));
}
