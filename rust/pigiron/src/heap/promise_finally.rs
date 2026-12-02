//! Persistent captures of the four native Promise finally function kinds.

use pigiron_promise_jobs::{CompartmentId, ValueId};

use super::{corrupt, u64_record, Heap, Object, ObjectId, Value};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

pub(super) const OBJECT_TAG: u8 = 0x0d;
const KEY_PREFIX: &[u8] = b"script-promise-finally/";
const MAX_RECORD_BYTES: usize = 25;

#[derive(Clone, Copy, Debug)]
pub(crate) enum FinallyCapture {
    Wrapper {
        reject: bool,
        callback: ValueId,
        constructor: ValueId,
    },
    Continuation {
        reject: bool,
        original: ValueId,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FinallySlots {
    pub(crate) home: CompartmentId,
    pub(crate) capture: FinallyCapture,
}

impl FinallySlots {
    pub(crate) fn home(self) -> CompartmentId {
        self.home
    }

    fn encode(self) -> Vec<u8> {
        let mut record = Vec::with_capacity(MAX_RECORD_BYTES);
        match self.capture {
            FinallyCapture::Wrapper {
                reject,
                callback,
                constructor,
            } => {
                record.push(u8::from(reject));
                record.extend(self.home.0.to_be_bytes());
                record.extend(callback.0.to_be_bytes());
                record.extend(constructor.0.to_be_bytes());
            }
            FinallyCapture::Continuation { reject, original } => {
                record.push(2 + u8::from(reject));
                record.extend(self.home.0.to_be_bytes());
                record.extend(original.0.to_be_bytes());
            }
        }
        record
    }

    fn decode(record: &[u8]) -> Result<Self, StoreError> {
        let value_id = |bytes| {
            let id = u64_record(bytes)?;
            if id == 0 {
                return Err(corrupt("zero Promise finally capture identity"));
            }
            Ok(ValueId(id))
        };
        let capture = match record {
            [tag @ (0 | 1), slots @ ..] if slots.len() == 24 => FinallyCapture::Wrapper {
                reject: *tag == 1,
                callback: value_id(&slots[8..16])?,
                constructor: value_id(&slots[16..24])?,
            },
            [tag @ (2 | 3), slots @ ..] if slots.len() == 16 => FinallyCapture::Continuation {
                reject: *tag == 3,
                original: value_id(&slots[8..16])?,
            },
            _ => return Err(corrupt("invalid Promise finally function record")),
        };
        Ok(Self {
            home: CompartmentId(u64_record(&record[1..9])?),
            capture,
        })
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_finally_function(
        &mut self,
        slots: FinallySlots,
    ) -> Result<ObjectId, StoreError> {
        if !self.script_profile().has_promise_methods() {
            return Err(corrupt(
                "Promise finally function requires checkpoint format 10",
            ));
        }
        let id = self.allocate_object_with(Object::PromiseFinallyFunction, |id| {
            vec![Change::Put(finally_key(id), slots.encode())]
        })?;
        let length = match slots.capture {
            FinallyCapture::Wrapper { .. } => 1.0,
            FinallyCapture::Continuation { .. } => 0.0,
        };
        let length_key: Vec<_> = "length".encode_utf16().collect();
        let name_key: Vec<_> = "name".encode_utf16().collect();
        if !self.define_data_property(
            id,
            &length_key,
            &Value::Number(length),
            false,
            false,
            true,
        )? || !self.define_data_property(id, &name_key, &Value::from(""), false, false, true)?
        {
            return Err(corrupt(
                "failed to initialize Promise finally function metadata",
            ));
        }
        Ok(id)
    }

    pub(crate) fn is_finally_function(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::PromiseFinallyFunction))
    }

    pub(crate) fn finally_slots(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<FinallySlots>, StoreError> {
        if !self.is_finally_function(id)? {
            return Ok(None);
        }
        let record = self
            .group
            .read_bounded(&finally_key(id), MAX_RECORD_BYTES)?
            .ok_or_else(|| corrupt("missing Promise finally function record"))?;
        FinallySlots::decode(&record).map(Some)
    }
}

fn finally_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [KEY_PREFIX, &id.to_bytes()].concat(),
    }
}

#[cfg(feature = "browser-cli")]
pub(crate) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    use super::{
        compartment::{compartment_key, CONSTRUCTOR},
        decode_value_for_profile, object_key,
        promise::{endowment_home_key, value_key, MAX_VALUE_BYTES, VALUE_PREFIX},
        Native, CONSTRUCTIBLE_CLOSURE_TAG,
    };

    let metadata = |id| points.get(&object_key(id, 1)).map(Vec::as_slice);
    let capture = |id: ValueId| {
        if id.0 == 0 {
            return Err(corrupt("zero Promise capture identity in transfer"));
        }
        let value = points
            .get(&value_key(id))
            .filter(|record| record.len() <= MAX_VALUE_BYTES)
            .ok_or_else(|| corrupt("missing or oversized Promise capture in transfer"))?;
        let value = decode_value_for_profile(value, profile)?;
        match value {
            Value::Object(id) => {
                let data = metadata(id)
                    .ok_or_else(|| corrupt("missing Promise capture object in transfer"))?;
                Object::decode(data, true)?;
            }
            Value::Native(Native::ByteOut { identity, tag }) if profile.has_promise_methods() => {
                if metadata(identity) != Some(&[4]) {
                    return Err(corrupt(
                        "invalid Promise capture endowment identity in transfer",
                    ));
                }
                let home = points
                    .get(&endowment_home_key(identity, tag))
                    .ok_or_else(|| {
                        corrupt("missing Promise capture endowment authority in transfer")
                    })?;
                let global = points
                    .get(&compartment_key(u64_record(home)?))
                    .ok_or_else(|| {
                        corrupt("missing Promise capture endowment compartment in transfer")
                    })?;
                if metadata(ObjectId::read(global)?) != Some(&[1]) {
                    return Err(corrupt(
                        "invalid Promise capture endowment compartment in transfer",
                    ));
                }
            }
            _ => {}
        }
        Ok(value)
    };
    let callable = |value| match value {
        Value::Native(native) => native.is_callable(profile),
        Value::Object(id) => matches!(
            metadata(id),
            Some([4 | OBJECT_TAG | CONSTRUCTIBLE_CLOSURE_TAG])
        ),
        _ => false,
    };
    let constructible = |value| match value {
        Value::Object(id) => {
            metadata(id) == Some(&[CONSTRUCTIBLE_CLOSURE_TAG])
                || (metadata(id) == Some(&[4])
                    && points.get(&object_key(id, CONSTRUCTOR)).map(Vec::as_slice) == Some(&[1]))
        }
        Value::Native(native) => {
            matches!(
                native,
                Native::Promise | Native::Map | Native::Uint8Array | Native::ErrorConstructor(_)
            ) || native.manifest_id().is_some_and(|id| {
                profile.manifest().object(id).is_some_and(|object| {
                    object.construct != pigiron_intrinsic_manifest::Dispatch::Absent
                })
            })
        }
        _ => false,
    };
    for (key, record) in points {
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && record.first() == Some(&OBJECT_TAG)
        {
            let id = ObjectId::read(&key.key[1..])?;
            if !profile.has_promise_methods()
                || record != &[OBJECT_TAG]
                || !points.contains_key(&finally_key(id))
            {
                return Err(corrupt(
                    "invalid Promise finally function metadata in transfer",
                ));
            }
        }
        if key.space != Space::Execution {
            continue;
        }
        if let Some(id) = key.key.strip_prefix(VALUE_PREFIX) {
            capture(ValueId(u64_record(id)?))?;
        } else if let Some(id) = key.key.strip_prefix(KEY_PREFIX) {
            let id = ObjectId::read(id)?;
            if !profile.has_promise_methods() || metadata(id) != Some(&[OBJECT_TAG]) {
                return Err(corrupt(
                    "invalid Promise finally function owner in transfer",
                ));
            }
            let slots = FinallySlots::decode(record)?;
            let global = points
                .get(&compartment_key(slots.home().0))
                .ok_or_else(|| corrupt("missing Promise finally compartment in transfer"))?;
            if metadata(ObjectId::read(global)?) != Some(&[1]) {
                return Err(corrupt("invalid Promise finally compartment in transfer"));
            }
            match slots.capture {
                FinallyCapture::Wrapper {
                    callback,
                    constructor,
                    ..
                } => {
                    if !callable(capture(callback)?) || !constructible(capture(constructor)?) {
                        return Err(corrupt(
                            "invalid Promise finally wrapper captures in transfer",
                        ));
                    }
                }
                FinallyCapture::Continuation { original, .. } => {
                    capture(original)?;
                }
            }
        } else if let Some(id) = key.key.strip_prefix(b"script-promise-capability/") {
            if record.len() == 24 {
                continue;
            }
            let [1, refs @ ..] = record.as_slice() else {
                return Err(corrupt(
                    "invalid generic Promise capability tag in transfer",
                ));
            };
            if !profile.has_promise_methods() || refs.len() != 24 {
                return Err(corrupt("invalid generic Promise capability in transfer"));
            }
            ObjectId::read(id)?;
            let result = capture(ValueId(u64_record(&refs[..8])?))?;
            let resolve = capture(ValueId(u64_record(&refs[8..16])?))?;
            let reject = capture(ValueId(u64_record(&refs[16..])?))?;
            if !matches!(result, Value::Object(_) | Value::Native(_))
                || !callable(resolve)
                || !callable(reject)
            {
                return Err(corrupt(
                    "invalid generic Promise capability values in transfer",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{object_key, test_trace::Traced};
    use crate::store::{MemoryStore, Store, StoreErrorKind};

    #[test]
    fn promise_value_requires_exact_endowment_enrollment_identity_and_home() {
        use crate::heap::{
            compartment_key, encode_value,
            promise::{endowment_home_key, value_key},
            Native,
        };

        let identity = ObjectId::from_bytes(1u64.to_be_bytes());
        let global = ObjectId::from_bytes(2u64.to_be_bytes());
        let unenrolled = ObjectId::from_bytes(3u64.to_be_bytes());
        let id = ValueId(1);
        let tag = 7u32;
        let value = Value::Native(Native::ByteOut { identity, tag });
        let enrollment = endowment_home_key(identity, tag);
        let home = compartment_key(0);
        let capture = value_key(id);
        let records = std::collections::BTreeMap::from([
            (capture.clone(), encode_value(&value)),
            (enrollment.clone(), vec![0; 8]),
            (home.clone(), global.to_bytes().to_vec()),
            (object_key(identity, 1), vec![4]),
            (object_key(global, 1), vec![1]),
            (object_key(unenrolled, 1), vec![4]),
        ]);
        let check = |records: std::collections::BTreeMap<PointKey, Vec<u8>>, valid| {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            group.enable_promise_methods_format().unwrap();
            group
                .stage_group(
                    &records
                        .iter()
                        .map(|(key, record)| Change::Put(key.clone(), record.clone()))
                        .collect::<Vec<_>>(),
                )
                .unwrap();
            let loaded = Heap::for_initialization(&mut group).promise_value(id);
            if valid {
                assert_eq!(loaded.unwrap(), value);
            } else {
                assert_eq!(loaded.unwrap_err().kind, StoreErrorKind::Corrupt);
            }
            #[cfg(feature = "browser-cli")]
            assert_eq!(
                validate_transfer(&records, crate::compiler::ScriptProfile::PromiseMethods).is_ok(),
                valid
            );
        };
        check(records.clone(), true);
        let predecessor = MemoryStore::new();
        let mut predecessor = predecessor.begin(None).unwrap();
        predecessor.enable_string_iterators_format().unwrap();
        let mut old_heap = Heap::for_initialization(&mut predecessor);
        old_heap.write_promise_value(id, &value).unwrap();
        assert_eq!(old_heap.promise_value(id).unwrap(), value);

        for key in [enrollment.clone(), home.clone(), object_key(identity, 1)] {
            let mut invalid = records.clone();
            invalid.remove(&key);
            check(invalid, false);
        }
        for (key, bytes) in [
            (
                capture.clone(),
                encode_value(&Value::Native(Native::ByteOut {
                    identity: unenrolled,
                    tag,
                })),
            ),
            (
                capture,
                encode_value(&Value::Native(Native::ByteOut {
                    identity,
                    tag: tag + 1,
                })),
            ),
            (enrollment.clone(), vec![0; 7]),
            (enrollment.clone(), vec![0; 9]),
            (enrollment, 3u64.to_be_bytes().to_vec()),
            (home, identity.to_bytes().to_vec()),
            (object_key(identity, 1), vec![1]),
        ] {
            let mut invalid = records.clone();
            invalid.insert(key, bytes);
            check(invalid, false);
        }
    }

    #[test]
    fn finally_record_is_exact_bounded_and_profile_specific() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_promise_methods_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let slots = FinallySlots {
            home: CompartmentId(0),
            capture: FinallyCapture::Wrapper {
                reject: true,
                callback: ValueId(3),
                constructor: ValueId(4),
            },
        };
        let function = heap.allocate_finally_function(slots).unwrap();
        let point = finally_key(function);
        let metadata = object_key(function, 1);
        let expected = vec![
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 4,
        ];
        assert_eq!(
            group.read(&[metadata.clone(), point.clone()]).unwrap(),
            [Some(vec![OBJECT_TAG]), Some(expected.clone())],
        );
        let mut group = Traced::new(group);
        let decoded = Heap::new(&mut group)
            .finally_slots(function)
            .unwrap()
            .unwrap();
        assert_eq!(decoded.encode(), expected);
        assert_eq!(
            group.reads.iter().find(|(key, _)| key == &point),
            Some(&(point.clone(), 25))
        );

        let mut bad_tag = expected.clone();
        bad_tag[0] = 4;
        let mut zero_callback = expected.clone();
        zero_callback[16] = 0;
        for change in [
            Change::Delete(point.clone()),
            Change::Put(point.clone(), vec![0; 26]),
            Change::Put(point.clone(), expected[..24].to_vec()),
            Change::Put(point.clone(), bad_tag),
            Change::Put(point.clone(), zero_callback),
        ] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            group.enable_promise_methods_format().unwrap();
            group.begin_delivery().unwrap();
            assert_eq!(
                Heap::new(&mut group)
                    .allocate_finally_function(slots)
                    .unwrap(),
                function
            );
            group.stage(&[change], &[]).unwrap();
            let error = Heap::new(&mut group).finally_slots(function).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
        }

        let old = MemoryStore::new();
        let mut old = old.begin(None).unwrap();
        old.enable_string_iterators_format().unwrap();
        old.begin_delivery().unwrap();
        old.stage(&[Change::Put(metadata, vec![OBJECT_TAG])], &[])
            .unwrap();
        assert_eq!(
            Heap::new(&mut old)
                .is_finally_function(function)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }

    #[cfg(feature = "browser-cli")]
    #[test]
    fn transfer_validates_owner_home_and_capture_roles() {
        use crate::compiler::ScriptProfile;
        use crate::heap::{encode_value, promise::value_key, Native};
        use std::collections::BTreeMap;

        let function = ObjectId::from_bytes(1u64.to_be_bytes());
        let global = ObjectId::from_bytes(2u64.to_be_bytes());
        let owner = object_key(function, 1);
        let slots_point = finally_key(function);
        let home = crate::heap::compartment_key(0);
        let callback = value_key(ValueId(1));
        let constructor = value_key(ValueId(2));
        let slots = FinallySlots {
            home: CompartmentId(0),
            capture: FinallyCapture::Wrapper {
                reject: false,
                callback: ValueId(1),
                constructor: ValueId(2),
            },
        };
        let image = BTreeMap::from([
            (owner.clone(), vec![OBJECT_TAG]),
            (slots_point.clone(), slots.encode()),
            (home.clone(), global.to_bytes().to_vec()),
            (object_key(global, 1), vec![1]),
            (
                callback.clone(),
                encode_value(&Value::Native(Native::PromiseThen)),
            ),
            (
                constructor.clone(),
                encode_value(&Value::Native(Native::Promise)),
            ),
        ]);
        let profile = ScriptProfile::PromiseMethods;
        assert!(validate_transfer(&image, profile).is_ok());
        assert!(validate_transfer(&image, ScriptProfile::StringIterators).is_err());
        for key in [&owner, &slots_point, &home, &callback, &constructor] {
            let mut invalid = image.clone();
            invalid.remove(key);
            assert!(validate_transfer(&invalid, profile).is_err());
        }
        for (key, record) in [
            (owner, vec![4]),
            (slots_point, vec![3; 25]),
            (home, function.to_bytes().to_vec()),
            (
                callback,
                encode_value(&Value::Native(Native::PromisePrototype)),
            ),
            (
                constructor,
                encode_value(&Value::Native(Native::PromiseThen)),
            ),
        ] {
            let mut invalid = image.clone();
            invalid.insert(key, record);
            assert!(validate_transfer(&invalid, profile).is_err());
        }
    }
}
