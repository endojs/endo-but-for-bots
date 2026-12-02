//! Point records for property descriptors and the dedicated well-known species key.

use super::{
    array_index, corrupt, decode_value, encode_value, is_length, object_key, property_key, Heap,
    ObjectId, ObjectKind, Value,
};
use crate::store::{Change, PointKey, StoreError, StoreGroup};

const ACCESSOR_TAG: u8 = 8;
// A profile 3 data descriptor with fixed attributes: non-writable,
// non-enumerable, configurable.
const FUNCTION_METADATA_TAG: u8 = 9;
// A callable Value is at most a Native byte-out reference: two tag bytes, a
// u64 endowment identity, and a u32 output tag.
const MAX_CALLABLE_BYTES: usize = 14;

pub(crate) enum OwnProperty {
    Data(Value),
    FunctionMetadata(Value),
    Accessor {
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    },
}

impl OwnProperty {
    fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if let [FUNCTION_METADATA_TAG, data @ ..] = record {
            return match decode_value(data)? {
                value @ Value::String(_) => Ok(Self::FunctionMetadata(value)),
                Value::Number(number)
                    if (0.0..=1024.0).contains(&number)
                        && number.fract() == 0.0
                        && !number.is_sign_negative() =>
                {
                    Ok(Self::FunctionMetadata(Value::Number(number)))
                }
                _ => Err(corrupt("invalid function metadata value")),
            };
        }
        let [ACCESSOR_TAG, rest @ ..] = record else {
            return decode_value(record).map(Self::Data);
        };
        let [flags, getter_length, accessors @ ..] = rest else {
            return Err(corrupt("short property accessor descriptor"));
        };
        if *flags > 3 || accessors.len() > 2 * MAX_CALLABLE_BYTES {
            return Err(corrupt("invalid property accessor descriptor"));
        }
        let (get, set) = accessors
            .split_at_checked(usize::from(*getter_length))
            .ok_or_else(|| corrupt("invalid property getter length"))?;
        Ok(Self::Accessor {
            get: decode_accessor(get)?,
            set: decode_accessor(set)?,
            enumerable: flags & 1 != 0,
            configurable: flags & 2 != 0,
        })
    }

    fn encode_accessor(
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Vec<u8> {
        let get = get.as_ref().map(encode_value).unwrap_or_default();
        let set = set.as_ref().map(encode_value).unwrap_or_default();
        let flags = u8::from(enumerable) | (u8::from(configurable) << 1);
        let mut record = vec![ACCESSOR_TAG, flags, get.len() as u8];
        record.extend(get);
        record.extend(set);
        record
    }
}

fn decode_accessor(record: &[u8]) -> Result<Option<Value>, StoreError> {
    if record.is_empty() {
        return Ok(None);
    }
    if record.len() > MAX_CALLABLE_BYTES {
        return Err(corrupt("property accessor exceeds callable bounds"));
    }
    let value = decode_value(record)?;
    match value {
        Value::Object(_) => Ok(Some(value)),
        Value::Native(native) if native.is_callable() => Ok(Some(value)),
        _ => Err(corrupt("property accessor is not callable")),
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn define_function_metadata(
        &mut self,
        id: ObjectId,
        name: Vec<u16>,
        arity: u16,
    ) -> Result<(), StoreError> {
        let properties = [
            ("name", Value::String(name)),
            ("length", Value::Number(f64::from(arity))),
        ];
        self.stage(&properties.map(|(name, value)| {
            let mut data = vec![FUNCTION_METADATA_TAG];
            data.extend(encode_value(&value));
            Change::Put(
                property_key(id, &name.encode_utf16().collect::<Vec<_>>()),
                data,
            )
        }))
    }

    pub(super) fn get_own_property_value(&mut self, key: PointKey) -> Result<Value, StoreError> {
        Ok(match self.read_own_property(key)? {
            Some(OwnProperty::Data(value) | OwnProperty::FunctionMetadata(value)) => value,
            Some(OwnProperty::Accessor { .. }) => {
                return Err(corrupt("property accessor requires an active VM receiver"));
            }
            None => Value::Undefined,
        })
    }

    pub(crate) fn property_getter(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<Option<Value>, StoreError> {
        Ok(match self.read_own_property(property_key(id, name))? {
            Some(OwnProperty::Accessor { get, .. }) => {
                self.check_accessors(get.iter())?;
                Some(get.unwrap_or(Value::Undefined))
            }
            _ => None,
        })
    }

    pub(crate) fn property_setter(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<Option<Value>, StoreError> {
        Ok(match self.read_own_property(property_key(id, name))? {
            Some(OwnProperty::Accessor { set, .. }) => {
                self.check_accessors(set.iter())?;
                Some(set.unwrap_or(Value::Undefined))
            }
            Some(OwnProperty::FunctionMetadata(_)) => Some(Value::Undefined),
            _ => None,
        })
    }

    pub(crate) fn delete_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<bool, StoreError> {
        if is_length(name) && self.kind(id)? == ObjectKind::Array {
            return Ok(false);
        }
        let key = property_key(id, name);
        match self.read_own_property(key.clone())? {
            Some(OwnProperty::Accessor {
                configurable: false,
                ..
            }) => return Ok(false),
            None => return Ok(true),
            _ => {}
        }
        self.stage(&[Change::Delete(key)])?;
        Ok(true)
    }

    pub(crate) fn species_property(
        &mut self,
        id: ObjectId,
    ) -> Result<Option<OwnProperty>, StoreError> {
        let property = self.read_own_property(species_key(id))?;
        if let Some(OwnProperty::Accessor { get, .. }) = &property {
            self.check_accessors(get.iter())?;
        }
        Ok(property)
    }

    /// Install a trusted conformance accessor on an ordinary string property.
    pub fn define_accessor_fixture(
        &mut self,
        id: ObjectId,
        name: &[u16],
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<(), StoreError> {
        match self.kind(id)? {
            ObjectKind::Array if is_length(name) || array_index(name).is_some() => {
                return Err(corrupt("fixture cannot replace Array indexed metadata"));
            }
            ObjectKind::Uint8Array => {
                return Err(corrupt("fixture accessor on a byte view"));
            }
            _ => {}
        }
        self.write_accessor(property_key(id, name), get, set, enumerable, configurable)
    }

    /// Install trusted conformance data under the well-known Symbol.species.
    pub fn set_species_fixture(&mut self, id: ObjectId, value: &Value) -> Result<(), StoreError> {
        self.kind(id)?;
        let key = species_key(id);
        if matches!(
            self.read_own_property(key.clone())?,
            Some(OwnProperty::Accessor {
                configurable: false,
                ..
            })
        ) {
            return Err(corrupt(
                "fixture cannot replace nonconfigurable species property",
            ));
        }
        self.stage(&[Change::Put(key, encode_value(value))])
    }

    /// Install a trusted conformance accessor under the well-known Symbol.species.
    pub fn define_species_accessor_fixture(
        &mut self,
        id: ObjectId,
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<(), StoreError> {
        self.kind(id)?;
        self.write_accessor(species_key(id), get, set, enumerable, configurable)
    }

    fn write_accessor(
        &mut self,
        key: PointKey,
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<(), StoreError> {
        self.check_accessors(get.iter().chain(set.iter()))?;
        if let Some(OwnProperty::Accessor {
            get: old_get,
            set: old_set,
            enumerable: old_enumerable,
            configurable: false,
        }) = self.read_own_property(key.clone())?
        {
            if !configurable && enumerable == old_enumerable && get == old_get && set == old_set {
                return Ok(());
            }
            return Err(corrupt("fixture cannot redefine nonconfigurable accessor"));
        }
        let record = OwnProperty::encode_accessor(get, set, enumerable, configurable);
        self.stage(&[Change::Put(key, record)])
    }

    fn check_accessors<'v>(
        &mut self,
        accessors: impl IntoIterator<Item = &'v Value>,
    ) -> Result<(), StoreError> {
        for callable in accessors {
            match callable {
                Value::Object(id) if self.kind(*id)? == ObjectKind::Function => {}
                Value::Native(native) if native.is_callable() => {}
                _ => return Err(corrupt("property accessor is not callable")),
            }
        }
        Ok(())
    }

    fn read_own_property(&mut self, key: PointKey) -> Result<Option<OwnProperty>, StoreError> {
        self.read(key)?
            .as_deref()
            .map(OwnProperty::decode)
            .transpose()
    }
}

fn species_key(id: ObjectId) -> PointKey {
    object_key(id, 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::Native,
        store::{MemoryStore, Store},
    };

    #[test]
    fn accessor_descriptors_are_exact_and_species_is_distinct_from_strings() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        let then: Vec<_> = "then".encode_utf16().collect();
        let species: Vec<_> = "@@species".encode_utf16().collect();
        let getter = Value::Native(Native::PromiseThen);

        heap.define_accessor_fixture(object, &then, Some(getter.clone()), None, false, false)
            .unwrap();
        assert!(heap.has_property(object, &then).unwrap());
        assert_eq!(heap.property_getter(object, &then).unwrap(), Some(getter));
        assert_eq!(
            heap.property_setter(object, &then).unwrap(),
            Some(Value::Undefined)
        );
        assert!(!heap.delete_property(object, &then).unwrap());
        assert!(heap
            .define_accessor_fixture(object, &then, None, None, false, false)
            .is_err());

        heap.set_property(object, &species, &Value::Bool(false))
            .unwrap();
        heap.set_species_fixture(object, &Value::Null).unwrap();
        assert_eq!(
            heap.get_property(object, &species).unwrap(),
            Value::Bool(false)
        );
        assert!(matches!(
            heap.species_property(object).unwrap(),
            Some(OwnProperty::Data(Value::Null))
        ));
        heap.define_species_accessor_fixture(object, None, None, true, true)
            .unwrap();
        assert!(matches!(
            heap.species_property(object).unwrap(),
            Some(OwnProperty::Accessor {
                get: None,
                set: None,
                enumerable: true,
                configurable: true
            })
        ));

        for invalid in [
            &[8, 4, 0][..],
            &[8, 0, 1],
            &[8, 0, 1, 0],
            &[8, 0, 0, 7, 12, 0],
        ] {
            assert!(OwnProperty::decode(invalid).is_err());
        }
    }
}
