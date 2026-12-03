//! Immutable Boolean and Number slots in ordinary object metadata.

use super::{
    corrupt, tagged,
    value::{decode_number, encode_number},
    Heap, Object, ObjectId,
};
use crate::{
    compiler::ScriptProfile,
    store::{StoreError, StoreGroup},
};

pub(super) const BOOLEAN_TAG: u8 = 0x12;
pub(super) const NUMBER_TAG: u8 = 0x13;

#[derive(Clone, Copy, Debug)]
pub(crate) enum BoxedScalarData {
    Boolean(bool),
    Number(f64),
}

impl BoxedScalarData {
    pub(super) fn encode(self) -> Vec<u8> {
        match self {
            Self::Boolean(value) => vec![BOOLEAN_TAG, u8::from(value)],
            Self::Number(value) => tagged(NUMBER_TAG, encode_number(value)),
        }
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        match record {
            [BOOLEAN_TAG, value @ (0 | 1)] => Ok(Self::Boolean(*value == 1)),
            [NUMBER_TAG, bytes @ ..] if bytes.len() == 8 => {
                decode_number(bytes.try_into().expect("eight bytes")).map(Self::Number)
            }
            _ => Err(corrupt("invalid boxed scalar metadata")),
        }
    }
}

pub(super) fn check_profile(profile: ScriptProfile) -> Result<(), StoreError> {
    if !profile.has_boxed_scalars() {
        return Err(corrupt("boxed scalar requires checkpoint format 23"));
    }
    Ok(())
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_boolean_object(&mut self, value: bool) -> Result<ObjectId, StoreError> {
        check_profile(self.script_profile())?;
        self.allocate_object(Object::BoxedScalar(BoxedScalarData::Boolean(value)))
    }

    pub(crate) fn allocate_number_object(&mut self, value: f64) -> Result<ObjectId, StoreError> {
        check_profile(self.script_profile())?;
        self.allocate_object(Object::BoxedScalar(BoxedScalarData::Number(value)))
    }

    pub(crate) fn boxed_scalar_data(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<BoxedScalarData>, StoreError> {
        Ok(match self.object(id)? {
            Object::BoxedScalar(data) => Some(data),
            _ => None,
        })
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer_point(
    key: &crate::store::PointKey,
    record: &[u8],
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    if key.space == crate::store::Space::Heap
        && matches!(key.key.as_slice(), [1, _, _, _, _, _, _, _, _])
        && matches!(record, [BOOLEAN_TAG | NUMBER_TAG, ..])
    {
        super::transfer_object(record, profile)?;
        ObjectId::read(&key.key[1..])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{object_key, test_trace::Traced, ObjectKind, Value},
        store::{Change, MemoryStore, Store, StoreErrorKind},
    };

    #[test]
    fn metadata_preserves_number_bits_and_requires_canonical_width() {
        for bits in [
            0x0000_0000_0000_0000,
            0x8000_0000_0000_0000,
            0x0000_0000_0000_0001,
            0x3ff8_0000_0000_0000,
            0x7ff0_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0x7ff8_0000_0000_0000,
        ] {
            let record = BoxedScalarData::Number(f64::from_bits(bits)).encode();
            assert_eq!(record, tagged(0x13, bits.to_be_bytes()));
            let BoxedScalarData::Number(value) = BoxedScalarData::decode(&record).unwrap() else {
                panic!("expected NumberData");
            };
            assert_eq!(value.to_bits(), bits);
        }
        for value in [false, true] {
            let record = BoxedScalarData::Boolean(value).encode();
            assert_eq!(record, [0x12, u8::from(value)]);
            assert!(matches!(
                BoxedScalarData::decode(&record).unwrap(),
                BoxedScalarData::Boolean(decoded) if decoded == value
            ));
        }
        let noncanonical_nan = 0xfff8_0000_0000_0001_u64;
        assert_eq!(
            BoxedScalarData::Number(f64::from_bits(noncanonical_nan)).encode(),
            tagged(0x13, 0x7ff8_0000_0000_0000_u64.to_be_bytes())
        );
        for record in malformed_records() {
            assert_eq!(
                BoxedScalarData::decode(&record).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }

    fn malformed_records() -> [Vec<u8>; 7] {
        [
            vec![0x12],
            vec![0x12, 2],
            vec![0x12, 0, 0],
            tagged(0x13, [0; 7]),
            tagged(0x13, [0; 9]),
            tagged(0x13, 0x7ff0_0000_0000_0001_u64.to_be_bytes()),
            tagged(0x13, 0xfff8_0000_0000_0000_u64.to_be_bytes()),
        ]
    }

    #[test]
    fn heap_uses_one_bounded_metadata_read_and_ordinary_shape() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_boxed_scalars_format().unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let boolean = heap.allocate_boolean_object(false).unwrap();
        let number = heap.allocate_number_object(-0.0).unwrap();
        let ordinary = heap.allocate(ObjectKind::Ordinary).unwrap();
        assert_ne!(boolean, number);
        assert_eq!(group.writes[0].len(), 2);
        assert_eq!(group.writes[1].len(), 2);
        group.reset();

        let mut heap = Heap::new(&mut group);
        assert!(matches!(
            heap.boxed_scalar_data(boolean).unwrap(),
            Some(BoxedScalarData::Boolean(false))
        ));
        assert_eq!(group.reads, [(object_key(boolean, 1), 25)]);
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.kind(boolean).unwrap(), ObjectKind::BooleanWrapper);
        assert_eq!(heap.kind(number).unwrap(), ObjectKind::NumberWrapper);
        assert!(heap.boxed_scalar_data(ordinary).unwrap().is_none());
        assert_eq!(heap.own_key_count(number).unwrap(), 0);
        assert!(heap.is_extensible(number).unwrap());
        let key = [u16::from(b'x')];
        heap.set_property(number, &key, &Value::Bool(true)).unwrap();
        heap.set_prototype_override(number, &Value::Null).unwrap();
        heap.prevent_extensions(number).unwrap();

        group.finish_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.own_key_count(number).unwrap(), 1);
        assert_eq!(heap.get_property(number, &key).unwrap(), Value::Bool(true));
        assert_eq!(heap.prototype_override(number).unwrap(), Some(Value::Null));
        assert!(!heap.is_extensible(number).unwrap());
        assert!(matches!(
            heap.boxed_scalar_data(number).unwrap(),
            Some(BoxedScalarData::Number(decoded)) if decoded.to_bits() == (-0.0_f64).to_bits()
        ));
    }

    #[test]
    fn cold_access_rejects_malformed_metadata_and_predecessor_use() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bitwise_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(
            heap.allocate_number_object(0.0).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(
            heap.allocate_boolean_object(false).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        for data in [BoxedScalarData::Boolean(true), BoxedScalarData::Number(0.0)] {
            heap.stage(&[Change::Put(object_key(object, 1), data.encode())])
                .unwrap();
            assert_eq!(
                heap.boxed_scalar_data(object).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }

        group.discard().unwrap();

        let mut group = store.begin(None).unwrap();
        group.enable_boxed_scalars_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        for record in malformed_records() {
            heap.stage(&[Change::Put(object_key(object, 1), record)])
                .unwrap();
            assert_eq!(
                heap.boxed_scalar_data(object).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }

    #[cfg(feature = "checkpoint-transfer")]
    #[test]
    fn transfer_validates_only_scalar_metadata_points() {
        let object = ObjectId::from_bytes(1u64.to_be_bytes());
        let metadata = object_key(object, 1);
        let valid = BoxedScalarData::Number(-0.0).encode();
        validate_transfer_point(&metadata, &valid, ScriptProfile::BoxedScalars).unwrap();
        assert_eq!(
            validate_transfer_point(&metadata, &valid, ScriptProfile::Bitwise)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
        for record in malformed_records() {
            assert_eq!(
                validate_transfer_point(&metadata, &record, ScriptProfile::BoxedScalars)
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
        validate_transfer_point(&object_key(object, 7), &valid, ScriptProfile::Bitwise).unwrap();
    }
}
