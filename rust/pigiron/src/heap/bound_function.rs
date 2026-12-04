//! Profile 13 points for bound functions and their persistent captures.

use super::{
    corrupt, decode_value_for_profile, encode_value,
    promise::MAX_VALUE_BYTES,
    property::{prototype_override_change, push_own_property, OwnProperty},
    property_index::initial_index,
    property_key, u32_record, Heap, Native, Object, ObjectId, ObjectKind, Value, MAX_STRING_UNITS,
};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

pub(super) const OBJECT_TAG: u8 = 0x0f;
pub(super) const KEY_PREFIX: &[u8] = b"script-bound-function/";
pub(super) const HEADER: u8 = 0;
pub(super) const TARGET: u8 = 1;
pub(super) const RECEIVER: u8 = 2;
pub(super) const ARGUMENT: u8 = 3;
pub(crate) const MAX_BOUND_ARGUMENTS: u32 = 65_536;
pub(crate) const MAX_BOUND_ARGUMENT_BYTES: u32 = 8_388_608;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BoundArguments {
    pub(crate) count: u32,
    pub(crate) bytes: u32,
}

impl BoundArguments {
    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != 8 {
            return Err(corrupt("invalid bound argument header length"));
        }
        let count = u32_record(&record[..4])?;
        let bytes = u32_record(&record[4..])?;
        if count > MAX_BOUND_ARGUMENTS
            || bytes > MAX_BOUND_ARGUMENT_BYTES
            || bytes < count
            || u64::from(bytes) > u64::from(count) * MAX_VALUE_BYTES as u64
        {
            return Err(corrupt("invalid bound argument header bounds"));
        }
        Ok(Self { count, bytes })
    }

    fn encode(self) -> Vec<u8> {
        [self.count.to_be_bytes(), self.bytes.to_be_bytes()].concat()
    }
}

pub(crate) fn bound_value_width(value: &Value) -> usize {
    match value {
        Value::String(units) => 1 + 2 * units.len(),
        Value::BigInt(payload) => 1 + payload.len(),
        _ => encode_capture(value).len(),
    }
}

fn encode_capture(value: &Value) -> Vec<u8> {
    match value {
        Value::Native(native) => encode_value(&Value::Native(
            native
                .manifest_id()
                .map_or(*native, Native::from_manifest_id),
        )),
        _ => encode_value(value),
    }
}

pub(super) fn point(id: ObjectId, slot: u8, index: Option<u32>) -> PointKey {
    let mut key = Vec::with_capacity(KEY_PREFIX.len() + 13);
    key.extend_from_slice(KEY_PREFIX);
    key.extend_from_slice(&id.to_bytes());
    key.push(slot);
    if let Some(index) = index {
        key.extend_from_slice(&index.to_be_bytes());
    }
    PointKey {
        space: Space::Execution,
        key,
    }
}

pub(super) fn header_key(id: ObjectId) -> PointKey {
    point(id, HEADER, None)
}

pub(crate) fn bound_capture_key(id: ObjectId, argument: Option<u32>) -> PointKey {
    point(
        id,
        if argument.is_some() {
            ARGUMENT
        } else {
            RECEIVER
        },
        argument,
    )
}

pub(crate) fn bound_capture_key_width(is_argument: bool) -> usize {
    KEY_PREFIX.len() + 9 + 4 * usize::from(is_argument)
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn bound_constructible(&mut self, id: ObjectId) -> Result<Option<bool>, StoreError> {
        Ok(match self.object(id)? {
            Object::BoundFunction { constructible } => Some(constructible),
            _ => None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn allocate_bound_function(
        &mut self,
        constructible: bool,
        prototype: &Value,
        length: f64,
        name: &[u16],
        target: &Value,
        receiver: &Value,
        args: &[Value],
    ) -> Result<ObjectId, StoreError> {
        if !self.script_profile().has_bound_functions() {
            return Err(corrupt("bound function requires checkpoint format 13"));
        }
        if args.len() > MAX_BOUND_ARGUMENTS as usize
            || name.len() > MAX_STRING_UNITS
            || length.is_nan()
            || length < 0.0
            || length.is_finite() && length.fract() != 0.0
            || length == 0.0 && length.is_sign_negative()
            || !matches!(prototype, Value::Object(_) | Value::Native(_) | Value::Null)
            || bound_value_width(target) > MAX_VALUE_BYTES
            || bound_value_width(receiver) > MAX_VALUE_BYTES
        {
            return Err(corrupt("invalid bound function metadata"));
        }
        let mut bytes = 0;
        for value in args {
            let width = bound_value_width(value);
            if width > MAX_VALUE_BYTES || width > MAX_BOUND_ARGUMENT_BYTES as usize - bytes {
                return Err(corrupt("invalid bound argument size"));
            }
            bytes += width;
        }
        let header = BoundArguments {
            count: args.len() as u32,
            bytes: bytes as u32,
        };

        let profile = self.script_profile();
        self.allocate_object_with(Object::BoundFunction { constructible }, |id| {
            let length_key = property_key(id, &"length".encode_utf16().collect::<Vec<_>>());
            let name_key = property_key(id, &"name".encode_utf16().collect::<Vec<_>>());
            let mut changes = Vec::with_capacity(15 + args.len());
            initial_index(id, &[length_key.clone(), name_key.clone()], &mut changes);
            push_own_property(
                profile,
                &mut changes,
                length_key,
                OwnProperty::encode_data(&Value::Number(length), false, false, true),
                false,
            );
            push_own_property(
                profile,
                &mut changes,
                name_key,
                OwnProperty::encode_data(&Value::String(name.to_vec()), false, false, true),
                false,
            );
            changes.extend([
                prototype_override_change(id, prototype),
                Change::Put(header_key(id), header.encode()),
                Change::Put(point(id, TARGET, None), encode_capture(target)),
                Change::Put(point(id, RECEIVER, None), encode_capture(receiver)),
            ]);
            changes.extend(args.iter().enumerate().map(|(index, value)| {
                Change::Put(
                    point(id, ARGUMENT, Some(index as u32)),
                    encode_capture(value),
                )
            }));
            changes
        })
    }

    pub(crate) fn bound_arguments(&mut self, id: ObjectId) -> Result<BoundArguments, StoreError> {
        let record = self
            .group
            .read_bounded(&header_key(id), 8)?
            .ok_or_else(|| corrupt("missing bound argument header"))?;
        BoundArguments::decode(&record)
    }

    pub(crate) fn bound_target(&mut self, id: ObjectId) -> Result<Value, StoreError> {
        let (target, _, object) = self.read_bound_value(point(id, TARGET, None))?;
        let callable = match target {
            Value::Object(target) => target < id && object.is_some_and(Object::is_callable),
            Value::Native(native) => native.is_callable(self.script_profile()),
            _ => false,
        };
        if !callable {
            return Err(corrupt("invalid bound function target"));
        }
        Ok(target)
    }

    pub(crate) fn bound_receiver(&mut self, id: ObjectId) -> Result<Value, StoreError> {
        self.read_bound_value(point(id, RECEIVER, None))
            .map(|(value, _, _)| value)
    }

    pub(crate) fn bound_argument(
        &mut self,
        id: ObjectId,
        index: u32,
    ) -> Result<(Value, usize), StoreError> {
        self.read_bound_value(point(id, ARGUMENT, Some(index)))
            .map(|(value, width, _)| (value, width))
    }

    fn read_bound_value(
        &mut self,
        key: PointKey,
    ) -> Result<(Value, usize, Option<Object>), StoreError> {
        let record = self
            .group
            .read_bounded(&key, MAX_VALUE_BYTES)?
            .ok_or_else(|| corrupt("missing bound function capture"))?;
        self.decode_bound_value_record(&record)
    }

    pub(crate) fn decode_bound_value(
        &mut self,
        record: &[u8],
    ) -> Result<(Value, usize, Option<ObjectKind>), StoreError> {
        let (value, width, object) = self.decode_bound_value_record(record)?;
        Ok((value, width, object.map(Object::kind)))
    }

    fn decode_bound_value_record(
        &mut self,
        record: &[u8],
    ) -> Result<(Value, usize, Option<Object>), StoreError> {
        let value = decode_capture(record, self.script_profile())?;
        let object = match value {
            Value::Object(id) => Some(self.object(id)?),
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.promise_endowment_home(identity, tag)?;
                None
            }
            _ => None,
        };
        Ok((value, record.len(), object))
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: crate::compiler::ScriptProfile,
) -> Result<(), StoreError> {
    use super::{
        compartment::compartment_key, object_key, promise::endowment_home_key,
        transfer_is_callable, transfer_is_constructor, transfer_object, u64_record,
        value::is_manifest_native_reference,
    };

    let metadata = |id| points.get(&object_key(id, 1)).map(Vec::as_slice);
    let required = |key: PointKey, max| {
        points
            .get(&key)
            .filter(|record| record.len() <= max)
            .map(Vec::as_slice)
            .ok_or_else(|| corrupt("missing or oversized bound function point in transfer"))
    };
    let validate_value = |value: &Value| -> Result<Option<Object>, StoreError> {
        super::symbol::validate_value_reference(points, value)?;
        match *value {
            Value::Object(id) => {
                let record = metadata(id)
                    .ok_or_else(|| corrupt("missing bound capture object in transfer"))?;
                transfer_object(record, profile).map(Some)
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                if metadata(identity) != Some(&[4]) {
                    return Err(corrupt(
                        "invalid bound capture endowment identity in transfer",
                    ));
                }
                let home = u64_record(required(endowment_home_key(identity, tag), 8)?)?;
                let global = ObjectId::read(required(compartment_key(home), 8)?)?;
                if metadata(global) != Some(&[1]) {
                    return Err(corrupt("invalid bound capture endowment home in transfer"));
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    };

    for (key, record) in points {
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && record.first() == Some(&OBJECT_TAG)
        {
            if !profile.has_bound_functions() {
                return Err(corrupt("bound function in predecessor transfer"));
            }
            let id = ObjectId::read(&key.key[1..])?;
            let Object::BoundFunction { constructible } = Object::decode(record, true, profile)?
            else {
                return Err(corrupt("invalid bound function brand in transfer"));
            };
            let prototype_record = required(object_key(id, 7), super::value::MAX_REFERENCE_BYTES)?;
            let prototype = decode_value_for_profile(prototype_record, profile)?;
            validate_value(&prototype)?;
            if !matches!(prototype, Value::Null | Value::Object(_) | Value::Native(_))
                || prototype == Value::Object(id)
                || matches!(prototype, Value::Native(native)
                    if native.intrinsic_identity().is_some()
                        && !is_manifest_native_reference(prototype_record))
            {
                return Err(corrupt("invalid bound function prototype in transfer"));
            }

            let target =
                decode_capture(required(point(id, TARGET, None), MAX_VALUE_BYTES)?, profile)?;
            let kind = validate_value(&target)?;
            if matches!(target, Value::Object(target) if target >= id)
                || !transfer_is_callable(&target, kind, profile)
            {
                return Err(corrupt("invalid bound function target in transfer"));
            }
            if transfer_is_constructor(&target, kind, points, profile)? != constructible {
                return Err(corrupt(
                    "bound function constructibility mismatch in transfer",
                ));
            }
            validate_value(&decode_capture(
                required(point(id, RECEIVER, None), MAX_VALUE_BYTES)?,
                profile,
            )?)?;
            let header = BoundArguments::decode(required(point(id, HEADER, None), 8)?)?;
            let mut bytes = 0;
            for index in 0..header.count {
                let raw = required(point(id, ARGUMENT, Some(index)), MAX_VALUE_BYTES)?;
                if raw.len() > header.bytes as usize - bytes {
                    return Err(corrupt("bound argument exceeds header size in transfer"));
                }
                validate_value(&decode_capture(raw, profile)?)?;
                bytes += raw.len();
            }
            if bytes != header.bytes as usize {
                return Err(corrupt("bound argument header byte mismatch in transfer"));
            }
        }
        let Some(rest) = key.key.strip_prefix(KEY_PREFIX) else {
            continue;
        };
        if key.space != Space::Execution || !profile.has_bound_functions() || rest.len() < 9 {
            return Err(corrupt("invalid bound capture key in transfer"));
        }
        let id = ObjectId::read(&rest[..8])?;
        if !matches!(metadata(id), Some([OBJECT_TAG, 0 | 1])) {
            return Err(corrupt("bound capture without owner in transfer"));
        }
        match &rest[8..] {
            [HEADER | TARGET | RECEIVER] => {}
            [ARGUMENT, index @ ..] => {
                let header = BoundArguments::decode(required(point(id, HEADER, None), 8)?)?;
                if u32_record(index)? >= header.count {
                    return Err(corrupt("bound argument outside header range in transfer"));
                }
            }
            _ => return Err(corrupt("invalid bound capture key suffix in transfer")),
        }
    }
    Ok(())
}

pub(super) fn decode_capture(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Value, StoreError> {
    let value = decode_value_for_profile(record, profile)?;
    if super::value::is_manifest_native_reference(record)
        && matches!(value, Value::Native(native) if native.manifest_id().is_none())
    {
        return Err(corrupt("noncanonical bound capture intrinsic encoding"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{object_key, test_trace::Traced, OwnKey},
        store::{MemoryStore, Store, StoreErrorKind},
    };

    #[test]
    fn creation_is_atomic_and_brand_and_captures_use_separate_points() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bound_functions_format().unwrap();
        let mut group = Traced::new(group);
        let target = Value::Native(Native::Map);
        let receiver = Value::String(vec![0xd800]);
        let args = [Value::Undefined, Value::Number(-0.0)];
        let id = Heap::for_initialization(&mut group)
            .allocate_bound_function(
                true,
                &Value::Null,
                2.0,
                &[0xd800],
                &target,
                &receiver,
                &args,
            )
            .unwrap();

        assert_eq!(group.writes.len(), 1);
        assert_eq!(group.writes[0].len(), 17);
        #[cfg(feature = "checkpoint-transfer")]
        {
            use crate::compiler::ScriptProfile;
            let mut points: std::collections::BTreeMap<_, _> = group.writes[0]
                .iter()
                .map(|change| match change {
                    Change::Put(key, record) => (key.clone(), record.clone()),
                    Change::Delete(_) => unreachable!("initialization only puts records"),
                })
                .collect();
            validate_transfer(&points, ScriptProfile::BoundFunctions).unwrap();
            assert!(validate_transfer(&points, ScriptProfile::ReflectionKeys).is_err());
            points.insert(point(id, ARGUMENT, Some(2)), vec![0]);
            assert!(validate_transfer(&points, ScriptProfile::BoundFunctions).is_err());
        }
        group.reset();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(heap.bound_constructible(id).unwrap(), Some(true));
        assert_eq!(group.reads, [(object_key(id, 1), 25)]);
        group.reset();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(
            heap.bound_arguments(id).unwrap(),
            BoundArguments {
                count: 2,
                bytes: 10
            }
        );
        assert_eq!(heap.bound_target(id).unwrap(), target);
        assert_eq!(heap.bound_receiver(id).unwrap(), receiver);
        assert_eq!(heap.bound_argument(id, 0).unwrap(), (Value::Undefined, 1));
        let (last, width) = heap.bound_argument(id, 1).unwrap();
        assert!(matches!(last, Value::Number(n) if n == 0.0 && n.is_sign_negative()));
        assert_eq!(width, 9);
        assert_eq!(
            group.reads,
            [
                (point(id, HEADER, None), 8),
                (point(id, TARGET, None), MAX_VALUE_BYTES),
                (point(id, RECEIVER, None), MAX_VALUE_BYTES),
                (point(id, ARGUMENT, Some(0)), MAX_VALUE_BYTES),
                (point(id, ARGUMENT, Some(1)), MAX_VALUE_BYTES),
            ]
        );

        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(heap.prototype_override(id).unwrap(), Some(Value::Null));
        let keys = |key: &str| OwnKey::String(key.encode_utf16().collect());
        assert_eq!(
            heap.own_keys(id, 2).unwrap(),
            Some(vec![keys("length"), keys("name")])
        );
        let property = heap
            .own_property(id, &"name".encode_utf16().collect::<Vec<_>>())
            .unwrap()
            .unwrap();
        assert!(property.configurable());
        assert!(!property.enumerable() && !property.writable());
        assert_eq!(property.into_data(), Some(Value::String(vec![0xd800])));
    }

    #[test]
    fn each_loaded_endowment_capture_checks_the_exact_authorized_identity_and_home() {
        use super::super::{compartment_key, promise::endowment_home_key};

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bound_functions_format().unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        let identity = heap.allocate(ObjectKind::Function).unwrap();
        let global = heap.allocate(ObjectKind::Ordinary).unwrap();
        let tag = 7;
        let value = Value::Native(Native::ByteOut { identity, tag });
        let id = heap
            .allocate_bound_function(
                false,
                &Value::Null,
                0.0,
                &[],
                &value,
                &value,
                std::slice::from_ref(&value),
            )
            .unwrap();
        let enrollment = endowment_home_key(identity, tag);
        group
            .stage_group(&[
                Change::Put(compartment_key(42), global.to_bytes().to_vec()),
                Change::Put(enrollment.clone(), 42u64.to_be_bytes().to_vec()),
            ])
            .unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(heap.bound_target(id).unwrap(), value);
        assert_eq!(heap.bound_receiver(id).unwrap(), value);
        assert_eq!(heap.bound_argument(id, 0).unwrap(), (value, 14));

        group
            .stage_group(&[Change::Put(enrollment, 43u64.to_be_bytes().to_vec())])
            .unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(
            heap.bound_target(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(
            heap.bound_receiver(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(
            heap.bound_argument(id, 0).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn invalid_bound_header_target_and_predecessor_brand_are_corruption() {
        for (record, expected) in [
            (
                [0, 0, 0, 0, 0, 0, 0, 0],
                Some(BoundArguments { count: 0, bytes: 0 }),
            ),
            ([0, 0, 0, 0, 0, 0, 0, 1], None),
            ([0, 0, 0, 1, 0, 0, 0, 0], None),
            ([0, 0, 0, 1, 0, 2, 0, 2], None),
        ] {
            assert_eq!(BoundArguments::decode(&record).ok(), expected);
        }
        let wrapper = ObjectId::from_bytes(1u64.to_be_bytes());
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_reflection_keys_format().unwrap();
        group
            .stage_group(&[super::super::object_change(
                wrapper,
                Object::BoundFunction {
                    constructible: false,
                },
            )])
            .unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(
            heap.kind(wrapper).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bound_functions_format().unwrap();
        group
            .stage_group(&[
                super::super::object_change(
                    wrapper,
                    Object::BoundFunction {
                        constructible: false,
                    },
                ),
                Change::Put(
                    point(wrapper, TARGET, None),
                    encode_value(&Value::Object(wrapper)),
                ),
            ])
            .unwrap();
        let mut heap = Heap::for_initialization(&mut group);
        assert_eq!(
            heap.bound_target(wrapper).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}
