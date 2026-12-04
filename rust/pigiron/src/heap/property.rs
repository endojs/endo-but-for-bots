//! Point records for property descriptors and object shape.

use pigiron_intrinsic_manifest::SymbolId;
use pigiron_object_descriptors::{self as descriptors, Descriptor, Patch, PatchKind, Property};

use crate::compiler::ScriptProfile;

use super::{
    array_index, corrupt, decode_value, decode_value_for_profile, encode_value,
    encoded_value_width, is_length, object_key,
    promise::MAX_VALUE_BYTES,
    property_key, string_index,
    value::{encode_intrinsic_reference, is_manifest_native_reference, MAX_REFERENCE_BYTES},
    Heap, Native, Object, ObjectId, ObjectKind, Value,
};
use crate::store::{Change, PointKey, PrecopyPoint, PrecopyRead, StoreError, StoreGroup};

const ACCESSOR_TAG: u8 = 8;
// A profile 3 data descriptor with fixed attributes: non-writable,
// non-enumerable, configurable.
const FUNCTION_METADATA_TAG: u8 = 9;
// A callable Value is at most a Native byte-out reference: two tag bytes, a
// u64 endowment identity, and a u32 output tag.
const MAX_LEGACY_CALLABLE_BYTES: usize = 14;
const DATA_DESCRIPTOR_TAG: u8 = 10;
pub(super) const DYNAMIC_SYMBOL_PREFIX: u8 = 0x17;

#[derive(Clone, Copy)]
pub(crate) enum SymbolKey {
    WellKnown(SymbolId),
    Dynamic(super::DynamicSymbolId),
}

impl SymbolKey {
    pub(crate) fn stored_width(self) -> usize {
        9 + match self {
            Self::WellKnown(symbol) if symbol.name() == "species" => 0,
            Self::WellKnown(symbol) => symbol.name().len(),
            Self::Dynamic(_) => 8,
        }
    }
}

impl From<SymbolId> for SymbolKey {
    fn from(symbol: SymbolId) -> Self {
        Self::WellKnown(symbol)
    }
}

impl From<super::DynamicSymbolId> for SymbolKey {
    fn from(symbol: super::DynamicSymbolId) -> Self {
        Self::Dynamic(symbol)
    }
}

pub(super) const STRING_PROPERTY_PREFIX: u8 = 2;
pub(super) const ENUMERABLE_PREFIX: u8 = 22;
const MAX_PROPERTY_BYTES: usize = 2 + MAX_VALUE_BYTES;
pub(super) const PROTOTYPE_PREFIX: u8 = 7;
pub(super) const SYMBOL_PREFIX: u8 = 8;
pub(super) const EXTENSIBILITY_PREFIX: u8 = 9;
pub(super) const ARRAY_LENGTH_PREFIX: u8 = 13;

/// Visit the Value fields without decoding scalar payloads.
pub(super) fn native_reference_fields(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<(&[u8], &[u8]), StoreError> {
    match record {
        [DATA_DESCRIPTOR_TAG, _, value @ ..] if profile.has_bindings() => Ok((value, &[])),
        [FUNCTION_METADATA_TAG, value @ ..] => Ok((value, &[])),
        [ACCESSOR_TAG, _, getter_length, accessors @ ..] => accessors
            .split_at_checked(usize::from(*getter_length))
            .ok_or_else(|| corrupt("invalid accessor getter width")),
        _ => Ok((record, &[])),
    }
}

pub(super) fn validate_native_reference(
    record: &[u8],
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    let (first, second) = native_reference_fields(record, profile)?;
    if matches!(first, [7, ..]) || matches!(second, [7, ..]) {
        OwnProperty::decode(record, profile)?;
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(super) fn validate_descriptor_references(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    record: &[u8],
) -> Result<(), StoreError> {
    use super::value::is_profiled_transfer_reference;
    let contains_reference = match record {
        [DATA_DESCRIPTOR_TAG, _, value @ ..] | [FUNCTION_METADATA_TAG, value @ ..] => {
            is_profiled_transfer_reference(value, profile)
        }
        [ACCESSOR_TAG, _, getter_length, accessors @ ..] => {
            let getter_length = usize::from(*getter_length);
            let get = &accessors[..getter_length.min(accessors.len())];
            let set = accessors.get(getter_length..).unwrap_or_default();
            profile.has_proxy()
                || is_profiled_transfer_reference(get, profile)
                || is_profiled_transfer_reference(set, profile)
        }
        _ => is_profiled_transfer_reference(record, profile),
    };
    if contains_reference {
        match OwnProperty::decode(record, profile)? {
            OwnProperty::Accessor { get, set, .. } if profile.has_proxy() => {
                for value in [get, set].into_iter().flatten() {
                    super::symbol::validate_passive_reference(points, profile, &value)?;
                    if let Value::Object(id) = value {
                        let header = points.get(&object_key(id, 1)).ok_or_else(|| {
                            corrupt("missing property accessor object in transfer")
                        })?;
                        if !Object::decode(header, profile.has_indexed_maps(), profile)?
                            .is_callable()
                        {
                            return Err(corrupt("property accessor is not callable in transfer"));
                        }
                    }
                }
            }
            property => {
                if let Some(value) = property.into_data() {
                    super::symbol::validate_passive_reference(points, profile, &value)?;
                }
            }
        }
    }
    Ok(())
}

pub(crate) enum OwnKeyData {
    String(usize),
    Symbol,
}

pub(crate) enum PropertyReadWork {
    StringUnits(usize),
    BigIntBytes(usize),
    RetainedBytes(usize, Option<OwnKeyData>),
    PackedBytes(usize),
}

pub(crate) enum WritebackWork<'a> {
    OldBigInt(usize),
    NewValue,
    Copies(&'a [usize]),
}

#[derive(Clone, Copy)]
pub(crate) enum DescriptorValueRead {
    Complete(usize),
    Get(Option<usize>),
    OwnKeyGet,
    JsonGet,
}

impl DescriptorValueRead {
    pub(crate) fn limit(self) -> Option<usize> {
        match self {
            Self::Complete(limit) => Some(limit),
            Self::Get(limit) => limit,
            Self::OwnKeyGet | Self::JsonGet => Some(usize::MAX),
        }
    }
}

fn data_offset(point: &mut dyn PrecopyPoint) -> Result<Option<usize>, StoreError> {
    Ok(match point.byte(0)? {
        Some(ACCESSOR_TAG) => None,
        Some(DATA_DESCRIPTOR_TAG) => Some(2),
        Some(FUNCTION_METADATA_TAG) => Some(1),
        _ => Some(0),
    })
}

fn precopy_value_width(
    point: &mut dyn PrecopyPoint,
    start: usize,
    width: usize,
    profile: ScriptProfile,
) -> Result<usize, StoreError> {
    // Compact primitives already use their canonical widths. A stored native
    // reference can instead spell an intrinsic that decodes to a compact tag.
    if point.byte(start)? != Some(7) {
        return Ok(width);
    }
    if width > MAX_REFERENCE_BYTES {
        return Err(corrupt("invalid native property reference width"));
    }
    let bytes = (start..start + width)
        .map(|index| {
            point
                .byte(index)?
                .ok_or_else(|| corrupt("short native property reference"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(encoded_value_width(&decode_value_for_profile(
        &bytes, profile,
    )?))
}

fn precopy_descriptor_width(
    point: &mut dyn PrecopyPoint,
    offset: Option<usize>,
    profile: ScriptProfile,
    read: DescriptorValueRead,
) -> Result<usize, StoreError> {
    if let Some(start) = offset {
        let width = point
            .len()
            .checked_sub(start)
            .ok_or_else(|| corrupt("short property descriptor"))?;
        return precopy_value_width(point, start, width, profile);
    }
    if matches!(
        read,
        DescriptorValueRead::Get(_) | DescriptorValueRead::OwnKeyGet | DescriptorValueRead::JsonGet
    ) {
        // The caller checks the getter result, not the getter's identity.
        return Ok(0);
    }
    let getter_width = usize::from(
        point
            .byte(2)?
            .ok_or_else(|| corrupt("short accessor descriptor"))?,
    );
    let setter_start = 3 + getter_width;
    let setter_width = point
        .len()
        .checked_sub(setter_start)
        .ok_or_else(|| corrupt("invalid property getter length"))?;
    let get = if getter_width == 0 {
        1
    } else {
        precopy_value_width(point, 3, getter_width, profile)?
    };
    let set = if setter_width == 0 {
        1
    } else {
        precopy_value_width(point, setter_start, setter_width, profile)?
    };
    Ok(get + set)
}

fn bigint_data_width(point: &mut dyn crate::store::PrecopyPoint) -> Result<usize, StoreError> {
    let tag = super::value::BIGINT_TAG;
    let offset = match point.byte(0)? {
        Some(first) if first == tag => return Ok(point.len()),
        Some(DATA_DESCRIPTOR_TAG) => 2,
        Some(FUNCTION_METADATA_TAG) => 1,
        _ => return Ok(0),
    };
    Ok(if point.byte(offset)? == Some(tag) {
        point.len() - offset
    } else {
        0
    })
}

pub(crate) enum OwnProperty {
    Data(Value),
    FunctionMetadata(Value),
    DataDescriptor {
        value: Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    },
    Accessor {
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    },
}

impl OwnProperty {
    pub(crate) fn writable(&self) -> bool {
        match self {
            Self::Data(_) => true,
            Self::DataDescriptor { writable, .. } => *writable,
            _ => false,
        }
    }

    pub(crate) fn enumerable(&self) -> bool {
        match self {
            Self::Data(_) => true,
            Self::FunctionMetadata(_) => false,
            Self::DataDescriptor { enumerable, .. } | Self::Accessor { enumerable, .. } => {
                *enumerable
            }
        }
    }

    pub(crate) fn configurable(&self) -> bool {
        match self {
            Self::Data(_) | Self::FunctionMetadata(_) => true,
            Self::DataDescriptor { configurable, .. } | Self::Accessor { configurable, .. } => {
                *configurable
            }
        }
    }

    pub(crate) fn into_data(self) -> Option<Value> {
        match self {
            Self::Data(value)
            | Self::FunctionMetadata(value)
            | Self::DataDescriptor { value, .. } => Some(value),
            Self::Accessor { .. } => None,
        }
    }

    fn into_descriptor(self) -> Descriptor<Value, Callable> {
        let enumerable = self.enumerable();
        let configurable = self.configurable();
        let writable = self.writable();
        let kind = match self {
            Self::Accessor { get, set, .. } => Property::Accessor {
                get: get.map(Callable::from_value),
                set: set.map(Callable::from_value),
            },
            _ => Property::Data {
                value: self.into_data().expect("data property"),
                writable,
            },
        };
        Descriptor {
            enumerable,
            configurable,
            kind,
        }
    }

    /// A packed String can occupy the whole point. Every UTF-16 code unit is valid,
    /// so the metadata probe needs only the attributes and the encoded length.
    pub(super) fn probe_string_enumerable(
        record: &[u8],
        profile: ScriptProfile,
    ) -> Result<Option<bool>, StoreError> {
        let (units, enumerable) = match record {
            [5, units @ ..] => (units, true),
            [FUNCTION_METADATA_TAG, 5, units @ ..] => (units, false),
            [DATA_DESCRIPTOR_TAG, flags, 5, units @ ..] => {
                if !profile.has_bindings() || *flags >= 7 {
                    return Err(corrupt("invalid data descriptor attributes"));
                }
                (units, flags & 2 != 0)
            }
            // Other valid encodings contain a fixed-size primitive or bounded references.
            _ => return Ok(None),
        };
        if units.len() % 2 != 0 || units.len() > MAX_VALUE_BYTES - 1 {
            return Err(corrupt("invalid String width in property descriptor"));
        }
        Ok(Some(enumerable))
    }

    fn probe_enumerable(record: &[u8], profile: ScriptProfile) -> Result<bool, StoreError> {
        if let Some(enumerable) = Self::probe_string_enumerable(record, profile)? {
            return Ok(enumerable);
        }
        Self::decode(record, profile).map(|property| property.enumerable())
    }

    pub(super) fn decode(record: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        let bindings = profile.has_bindings();
        if let [DATA_DESCRIPTOR_TAG, flags, data @ ..] = record {
            if !bindings || *flags >= 7 {
                return Err(corrupt("invalid data descriptor attributes"));
            }
            return Ok(Self::DataDescriptor {
                value: decode_value_for_profile(data, profile)?,
                writable: flags & 1 != 0,
                enumerable: flags & 2 != 0,
                configurable: flags & 4 != 0,
            });
        }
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
            return decode_value_for_profile(record, profile).map(Self::Data);
        };
        let [flags, getter_length, accessors @ ..] = rest else {
            return Err(corrupt("short property accessor descriptor"));
        };
        let max_accessor_bytes = if bindings {
            MAX_REFERENCE_BYTES
        } else {
            MAX_LEGACY_CALLABLE_BYTES
        };
        if *flags > 3 || accessors.len() > 2 * max_accessor_bytes {
            return Err(corrupt("invalid property accessor descriptor"));
        }
        let (get, set) = accessors
            .split_at_checked(usize::from(*getter_length))
            .ok_or_else(|| corrupt("invalid property getter length"))?;
        Ok(Self::Accessor {
            get: decode_accessor(get, max_accessor_bytes, profile)?,
            set: decode_accessor(set, max_accessor_bytes, profile)?,
            enumerable: flags & 1 != 0,
            configurable: flags & 2 != 0,
        })
    }

    pub(super) fn encode_data(
        value: &Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Vec<u8> {
        let data = encode_value(value);
        if writable && enumerable && configurable {
            return data;
        }
        let flags =
            u8::from(writable) | (u8::from(enumerable) << 1) | (u8::from(configurable) << 2);
        let mut record = vec![DATA_DESCRIPTOR_TAG, flags];
        record.extend(data);
        record
    }

    pub(super) fn encode_accessor(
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

// A callable is either a heap identity or a native identity.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Callable {
    Heap(ObjectId),
    Native(Native),
}

impl Callable {
    fn from_value(value: Value) -> Self {
        match value {
            Value::Object(id) => Self::Heap(id),
            Value::Native(native) => Self::Native(native),
            _ => unreachable!("validated callable value"),
        }
    }

    fn into_value(self) -> Value {
        match self {
            Self::Heap(id) => Value::Object(id),
            Self::Native(native) => Value::Native(native),
        }
    }
}

fn decode_accessor(
    record: &[u8],
    max_bytes: usize,
    profile: ScriptProfile,
) -> Result<Option<Value>, StoreError> {
    if record.is_empty() {
        return Ok(None);
    }
    if record.len() > max_bytes {
        return Err(corrupt("property accessor exceeds callable bounds"));
    }
    let value = decode_value_for_profile(record, profile)?;
    match value {
        Value::Object(_) => Ok(Some(value)),
        Value::Native(native) if native.is_callable(profile) => Ok(Some(value)),
        _ => Err(corrupt("property accessor is not callable")),
    }
}

pub(super) fn prototype_override_change(id: ObjectId, prototype: &Value) -> Change {
    let record = match prototype {
        Value::Native(native) => native
            .intrinsic_identity()
            .map_or_else(|| encode_value(prototype), encode_intrinsic_reference),
        _ => encode_value(prototype),
    };
    Change::Put(object_key(id, PROTOTYPE_PREFIX), record)
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn define_function_metadata(
        &mut self,
        id: ObjectId,
        name: Vec<u16>,
        arity: u16,
    ) -> Result<(), StoreError> {
        self.define_function_metadata_properties(
            id,
            [
                ("name", Value::String(name)),
                ("length", Value::Number(f64::from(arity))),
            ],
        )
    }

    pub(crate) fn define_function_metadata_length_first(
        &mut self,
        id: ObjectId,
        name: Vec<u16>,
        arity: u16,
    ) -> Result<(), StoreError> {
        self.define_function_metadata_properties(
            id,
            [
                ("length", Value::Number(f64::from(arity))),
                ("name", Value::String(name)),
            ],
        )
    }

    fn define_function_metadata_properties(
        &mut self,
        id: ObjectId,
        properties: [(&str, Value); 2],
    ) -> Result<(), StoreError> {
        let changes = properties.map(|(name, value)| {
            let mut data = vec![FUNCTION_METADATA_TAG];
            data.extend(encode_value(&value));
            Change::Put(
                property_key(id, &name.encode_utf16().collect::<Vec<_>>()),
                data,
            )
        });
        if self.is_bindings_format() {
            for change in changes {
                let Change::Put(key, data) = change else {
                    unreachable!("metadata is materialized as data records");
                };
                self.put_own_property(id, key, data, false)?;
            }
            Ok(())
        } else {
            self.stage(&changes)
        }
    }

    pub(super) fn get_own_property_value(&mut self, key: PointKey) -> Result<Value, StoreError> {
        match self.read_own_property(key)? {
            Some(property) => property
                .into_data()
                .ok_or_else(|| corrupt("property accessor requires an active VM receiver")),
            None => Ok(Value::Undefined),
        }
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
            Some(property) if !property.writable() => Some(Value::Undefined),
            _ => None,
        })
    }

    pub(crate) fn delete_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<bool, StoreError> {
        if (is_length(name) || self.is_bindings_format())
            && match self.object(id)? {
                Object::Array(_) => is_length(name),
                Object::String(length) => is_length(name) || string_index(name, length).is_some(),
                _ => false,
            }
        {
            return Ok(false);
        }
        self.delete_own_property(id, property_key(id, name))
    }

    /// Replace with a complete writable/enumerable/configurable data descriptor.
    /// The old value is irrelevant to admission for this particular patch.
    pub(crate) fn define_writeback_data<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        name: &[u16],
        value: &Value,
        mut meter: impl FnMut(WritebackWork<'_>) -> Result<(), E>,
    ) -> Result<bool, E> {
        let object = self.object(id)?;
        if matches!(object, Object::String(length) if is_length(name) || string_index(name, length).is_some())
        {
            return Ok(false);
        }
        let key_width = 9 + 2 * name.len();
        meter(WritebackWork::Copies(&[key_width]))?;
        let key = property_key(id, name);
        let present = match self.probe_writeback_property(&key, &mut meter)? {
            Some(false) => return Ok(false),
            Some(true) => true,
            None if self.is_extensible(id)? => false,
            None => return Ok(false),
        };
        meter(WritebackWork::NewValue)?;
        let new_length = if let Object::Array(length) = object {
            if let Some(index) = array_index(name).filter(|&index| index >= length) {
                if !self.array_length_writable(id)? {
                    return Ok(false);
                }
                Some(index + 1)
            } else {
                None
            }
        } else {
            None
        };

        // The descriptor, Enumerable point, and optional dense-index insertion
        // each have their own staged copy, in addition to the probe key above.
        let mut copies = [key_width, encoded_value_width(value), 0, 0, 0, 0];
        let count = if present {
            2
        } else {
            // Suffix, reverse probe key, slot body and staged reverse key.
            copies[2..].copy_from_slice(&[key_width - 8, key_width + 1, key_width, key_width + 1]);
            copies.len()
        };
        meter(WritebackWork::Copies(&copies[..count]))?;
        let mut changes = Vec::new();
        if !present {
            self.index_new_property(id, &key, &mut changes)?;
        }
        push_own_property(
            self.script_profile(),
            &mut changes,
            key,
            encode_value(value),
            true,
        );
        if let Some(length) = new_length {
            changes.push(super::object_change(id, Object::Array(length)));
        }
        self.stage(&changes)?;
        Ok(true)
    }

    pub(crate) fn delete_writeback_data<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        name: &[u16],
        mut meter: impl FnMut(WritebackWork<'_>) -> Result<(), E>,
    ) -> Result<bool, E> {
        if match self.object(id)? {
            Object::Array(_) => is_length(name),
            Object::String(length) => is_length(name) || string_index(name, length).is_some(),
            _ => false,
        } {
            return Ok(false);
        }
        let key_width = 9 + 2 * name.len();
        meter(WritebackWork::Copies(&[key_width]))?;
        let key = property_key(id, name);
        let (configurable, old_bigint) = {
            let mut old_bigint = false;
            let configurable = self.probe_writeback_property(&key, |work| {
                old_bigint = matches!(work, WritebackWork::OldBigInt(_));
                meter(work)
            })?;
            (configurable, old_bigint)
        };
        match configurable {
            None => return Ok(true),
            Some(false) => return Ok(false),
            Some(true) => {}
        }
        if old_bigint {
            meter(WritebackWork::OldBigInt(key_width))?;
        }
        // Account for the selected slot body and derived point keys before
        // building them. The relocated slot has a potentially different width.
        let suffix = key_width - 8;
        let reverse = key_width + 1;
        meter(WritebackWork::Copies(&[
            suffix, reverse, suffix, reverse, key_width, reverse, key_width,
        ]))?;
        let relocated = self.relocated_key_slot_width(id, &key)?;
        if relocated != 0 {
            meter(WritebackWork::Copies(&[
                relocated,
                relocated + 1,
                relocated + 1,
            ]))?;
        }
        let mut changes = Vec::new();
        self.index_deleted_property(id, &key, &mut changes)?;
        changes.push(Change::Delete(enumerable_key(key.clone())));
        changes.push(Change::Delete(key));
        self.stage(&changes)?;
        Ok(true)
    }

    fn probe_writeback_property<E: From<StoreError>>(
        &mut self,
        key: &PointKey,
        mut meter: impl FnMut(WritebackWork<'_>) -> Result<(), E>,
    ) -> Result<Option<bool>, E> {
        let mut configurable = None;
        let mut failure = None;
        self.group
            .read_bounded_with_probe(key, MAX_PROPERTY_BYTES, &mut |point| {
                configurable = Some(match point.byte(0)? {
                    Some(ACCESSOR_TAG) => {
                        let flags = point
                            .byte(1)?
                            .filter(|&flags| flags <= 3)
                            .ok_or_else(|| corrupt("invalid property accessor attributes"))?;
                        let getter = point
                            .byte(2)?
                            .ok_or_else(|| corrupt("short accessor descriptor"))?;
                        if point.len() - 3 > 2 * MAX_REFERENCE_BYTES
                            || usize::from(getter) > point.len() - 3
                        {
                            return Err(corrupt("invalid accessor descriptor width"));
                        }
                        flags & 2 != 0
                    }
                    Some(DATA_DESCRIPTOR_TAG) => {
                        let flags = point
                            .byte(1)?
                            .filter(|&flags| flags < 7)
                            .ok_or_else(|| corrupt("invalid data descriptor attributes"))?;
                        flags & 4 != 0
                    }
                    Some(_) => true,
                    None => return Err(corrupt("empty own property record")),
                });
                if let Some(start) = data_offset(point)? {
                    let tag = point
                        .byte(start)?
                        .ok_or_else(|| corrupt("missing property value"))?;
                    let width = point.len() - start;
                    if tag == 5 && (width > MAX_VALUE_BYTES || (width - 1) % 2 != 0) {
                        return Err(corrupt("invalid String width in property descriptor"));
                    }
                }
                let bigint = bigint_data_width(point)?;
                if bigint != 0 {
                    failure = meter(WritebackWork::OldBigInt(point.len() + bigint)).err();
                }
                // Metadata is sufficient. Never ask the store to copy this body.
                Ok(false)
            })?;
        match failure {
            Some(error) => Err(error),
            None => Ok(configurable),
        }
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
        match self.object(id)? {
            Object::Array(_) if is_length(name) || array_index(name).is_some() => {
                return Err(corrupt("fixture cannot replace Array indexed metadata"));
            }
            Object::Uint8Array(_) => {
                return Err(corrupt("fixture accessor on a byte view"));
            }
            Object::String(length) if is_length(name) || string_index(name, length).is_some() => {
                return Err(corrupt("fixture cannot replace String exotic metadata"));
            }
            _ => {}
        }
        self.write_accessor(
            id,
            property_key(id, name),
            get,
            set,
            enumerable,
            configurable,
        )
    }

    /// Install trusted conformance data under the well-known Symbol.species.
    pub fn set_species_fixture(&mut self, id: ObjectId, value: &Value) -> Result<(), StoreError> {
        self.check_value_profile(value)?;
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
        self.put_own_property(id, key, encode_value(value), true)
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
        self.write_accessor(id, species_key(id), get, set, enumerable, configurable)
    }

    fn write_accessor(
        &mut self,
        id: ObjectId,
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
        self.put_own_property(id, key, record, enumerable)
    }

    fn check_accessors<'v>(
        &mut self,
        accessors: impl IntoIterator<Item = &'v Value>,
    ) -> Result<(), StoreError> {
        let profile = self.script_profile();
        for callable in accessors {
            let is_callable = match callable {
                Value::Object(id) if profile.has_proxy() => self.raw_object(*id)?.is_callable(),
                Value::Object(id) => self.kind(*id)? == ObjectKind::Function,
                Value::Native(native) => native.is_callable(profile),
                _ => false,
            };
            if !is_callable {
                return Err(corrupt("property accessor is not callable"));
            }
        }
        Ok(())
    }

    fn read_own_property(&mut self, key: PointKey) -> Result<Option<OwnProperty>, StoreError> {
        self.read_own_property_metered(key, false, |_| Ok(()))
    }

    fn read_own_property_metered<E: From<StoreError>>(
        &mut self,
        key: PointKey,
        meter_bigint: bool,
        mut meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        use crate::store::PrecopyRead;

        let record = if meter_bigint {
            let mut failure = None;
            let read =
                self.group
                    .read_bounded_with_probe(&key, MAX_PROPERTY_BYTES, &mut |body| {
                        let width = bigint_data_width(body)?;
                        if width != 0 {
                            failure =
                                meter(PropertyReadWork::BigIntBytes(body.len() + width)).err();
                        }
                        Ok(failure.is_none())
                    })?;
            match read {
                PrecopyRead::Missing => None,
                PrecopyRead::Refused => {
                    return Err(failure.unwrap_or_else(|| {
                        corrupt("point refused without a debit failure").into()
                    }))
                }
                PrecopyRead::Present(body) => Some(body),
            }
        } else if self.is_bindings_format() {
            self.group.read_bounded(&key, MAX_PROPERTY_BYTES)?
        } else {
            self.read(key)?
        };
        let Some(record) = record else {
            return Ok(None);
        };
        if let [5, units @ ..]
        | [FUNCTION_METADATA_TAG, 5, units @ ..]
        | [DATA_DESCRIPTOR_TAG, _, 5, units @ ..] = record.as_slice()
        {
            meter(PropertyReadWork::StringUnits(units.len() / 2))?;
        }
        Ok(Some(OwnProperty::decode(&record, self.script_profile())?))
    }

    fn read_descriptor_value<E: From<StoreError>>(
        &mut self,
        key: PointKey,
        read: DescriptorValueRead,
        mut meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        let profile = self.script_profile();
        let mut failure = None;
        let record =
            self.group
                .read_bounded_with_probe(&key, MAX_PROPERTY_BYTES, &mut |point| {
                    let offset = data_offset(point)?;
                    if read.limit().is_some() {
                        let width = precopy_descriptor_width(point, offset, profile, read)?;
                        let key =
                            if let (DescriptorValueRead::OwnKeyGet, Some(start)) = (read, offset) {
                                match point.byte(start)? {
                                    Some(5) => {
                                        if !(1..=MAX_VALUE_BYTES).contains(&width)
                                            || (width - 1) % 2 != 0
                                        {
                                            return Err(corrupt(
                                                "invalid String width in property descriptor",
                                            ));
                                        }
                                        Some(OwnKeyData::String((width - 1) / 2))
                                    }
                                    Some(
                                        super::value::SYMBOL_TAG | super::value::DYNAMIC_SYMBOL_TAG,
                                    ) => Some(OwnKeyData::Symbol),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                        if let Err(error) = meter(PropertyReadWork::RetainedBytes(width, key)) {
                            failure = Some(error);
                            return Ok(false);
                        }
                    }
                    if matches!(read, DescriptorValueRead::JsonGet) {
                        if let Err(error) = meter(PropertyReadWork::PackedBytes(point.len())) {
                            failure = Some(error);
                            return Ok(false);
                        }
                    }
                    if let Some(start) = offset {
                        let width = point
                            .len()
                            .checked_sub(start)
                            .ok_or_else(|| corrupt("short property descriptor"))?;
                        let work = match point.byte(start)? {
                            Some(5)
                                if (1..=MAX_VALUE_BYTES).contains(&width)
                                    && (width - 1) % 2 == 0 =>
                            {
                                Some(PropertyReadWork::StringUnits((width - 1) / 2))
                            }
                            Some(5) => {
                                return Err(corrupt("invalid String width in property descriptor"))
                            }
                            Some(super::value::BIGINT_TAG) => {
                                Some(PropertyReadWork::BigIntBytes(point.len() + width))
                            }
                            _ => None,
                        };
                        if let Some(work) = work {
                            failure = meter(work).err();
                        }
                    }
                    Ok(failure.is_none())
                })?;
        let property = match record {
            PrecopyRead::Missing => return Ok(None),
            PrecopyRead::Refused => {
                return Err(failure.unwrap_or_else(|| {
                    corrupt("point refused without a descriptor limit or debit failure").into()
                }))
            }
            PrecopyRead::Present(record) => OwnProperty::decode(&record, profile)?,
        };
        if let OwnProperty::Accessor { get, set, .. } = &property {
            self.check_accessors(get.iter().chain(set.iter()))?;
        }
        Ok(Some(property))
    }
}

fn species_key(id: ObjectId) -> PointKey {
    object_key(id, 6)
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn own_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<Option<OwnProperty>, StoreError> {
        self.own_property_with_string_meter(id, name, |_| Ok(()))
    }

    pub(crate) fn own_property_with_string_meter<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        name: &[u16],
        mut meter: impl FnMut(usize) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        self.own_property_metered(id, name, false, |work| match work {
            PropertyReadWork::StringUnits(units) => meter(units),
            PropertyReadWork::BigIntBytes(_) => unreachable!("BigInt meter disabled"),
            PropertyReadWork::RetainedBytes(..) | PropertyReadWork::PackedBytes(_) => {
                unreachable!("descriptor retention disabled")
            }
        })
    }

    pub(crate) fn own_property_metered<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        name: &[u16],
        meter_bigint: bool,
        mut meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        let object = self.object(id)?;
        if let super::Object::Array(length) = object {
            if is_length(name) {
                return Ok(Some(OwnProperty::DataDescriptor {
                    value: Value::Number(f64::from(length)),
                    writable: self.array_length_writable(id)?,
                    enumerable: false,
                    configurable: false,
                }));
            }
        }
        if let Object::String(length) = object {
            if let Some(property) = self.string_exotic_property(id, length, name)? {
                if let OwnProperty::DataDescriptor {
                    value: Value::String(units),
                    ..
                } = &property
                {
                    meter(PropertyReadWork::StringUnits(units.len()))?;
                }
                return Ok(Some(property));
            }
        }
        let property =
            self.read_own_property_metered(property_key(id, name), meter_bigint, meter)?;
        if let Some(OwnProperty::Accessor { get, set, .. }) = &property {
            self.check_accessors(get.iter().chain(set.iter()))?;
        }
        Ok(property)
    }

    pub(crate) fn own_descriptor_value<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        name: &[u16],
        read: DescriptorValueRead,
        mut meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        match self.object(id)? {
            Object::Array(length) if is_length(name) => {
                meter(PropertyReadWork::RetainedBytes(9, None))?;
                return Ok(Some(OwnProperty::DataDescriptor {
                    value: Value::Number(f64::from(length)),
                    writable: self.array_length_writable(id)?,
                    enumerable: false,
                    configurable: false,
                }));
            }
            Object::String(length) if is_length(name) || string_index(name, length).is_some() => {
                if is_length(name) {
                    meter(PropertyReadWork::RetainedBytes(9, None))?;
                } else {
                    meter(PropertyReadWork::RetainedBytes(
                        3,
                        Some(OwnKeyData::String(1)),
                    ))?;
                    meter(PropertyReadWork::StringUnits(1))?;
                }
                return Ok(self.string_exotic_property(id, length, name)?);
            }
            _ => {}
        }
        self.read_descriptor_value(property_key(id, name), read, meter)
    }

    pub(crate) fn own_symbol_descriptor_value<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        symbol: SymbolKey,
        read: DescriptorValueRead,
        meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        self.kind(id)?;
        self.read_descriptor_value(symbol_key(id, symbol), read, meter)
    }

    // The class validator has already authenticated the constructor brand. Read
    // the descriptor point directly so a forged accessor cannot add more reads.
    pub(crate) fn class_prototype_descriptor(
        &mut self,
        constructor: ObjectId,
    ) -> Result<Option<OwnProperty>, StoreError> {
        let prototype = "prototype".encode_utf16().collect::<Vec<_>>();
        self.read_own_property(property_key(constructor, &prototype))
    }

    /// Read presence and Enumerable without transferring the packed descriptor.
    pub(super) fn stored_own_enumerable(
        &mut self,
        id: ObjectId,
        name: &[u16],
    ) -> Result<Option<bool>, StoreError> {
        let key = enumerable_key(property_key(id, name));
        match self.group.read_bounded(&key, 1)?.as_deref() {
            None => Ok(None),
            Some([0]) => Ok(Some(false)),
            Some([1]) => Ok(Some(true)),
            _ => Err(corrupt("invalid own property Enumerable flag")),
        }
    }

    pub(crate) fn own_symbol_property(
        &mut self,
        id: ObjectId,
        symbol: impl Into<SymbolKey>,
    ) -> Result<Option<OwnProperty>, StoreError> {
        self.kind(id)?;
        self.checked_own_property(symbol_key(id, symbol.into()))
    }

    pub(crate) fn own_symbol_property_metered<E: From<StoreError>>(
        &mut self,
        id: ObjectId,
        symbol: SymbolKey,
        meter: impl FnMut(PropertyReadWork) -> Result<(), E>,
    ) -> Result<Option<OwnProperty>, E> {
        self.kind(id)?;
        let property = self.read_own_property_metered(symbol_key(id, symbol), true, meter)?;
        if let Some(OwnProperty::Accessor { get, set, .. }) = &property {
            self.check_accessors(get.iter().chain(set.iter()))?;
        }
        Ok(property)
    }

    pub(crate) fn own_symbol_enumerable(
        &mut self,
        id: ObjectId,
        symbol: impl Into<SymbolKey>,
    ) -> Result<bool, StoreError> {
        self.kind(id)?;
        let record = self
            .group
            .read_bounded(&symbol_key(id, symbol.into()), MAX_PROPERTY_BYTES)?;
        record.as_deref().map_or(Ok(false), |bytes| {
            OwnProperty::probe_enumerable(bytes, self.script_profile())
        })
    }

    pub(crate) fn probe_symbol_enumerable(
        &mut self,
        id: ObjectId,
        symbol: SymbolKey,
    ) -> Result<bool, StoreError> {
        Ok(self.probe_symbol_attributes(id, symbol)?.unwrap_or(false))
    }

    pub(crate) fn probe_symbol_attributes(
        &mut self,
        id: ObjectId,
        symbol: SymbolKey,
    ) -> Result<Option<bool>, StoreError> {
        self.kind(id)?;
        let mut enumerable = None;
        self.group.read_bounded_with_probe(
            &symbol_key(id, symbol),
            MAX_PROPERTY_BYTES,
            &mut |point| {
                enumerable = Some(match point.byte(0)? {
                    Some(ACCESSOR_TAG) => {
                        point
                            .byte(1)?
                            .filter(|flags| *flags <= 3)
                            .ok_or_else(|| corrupt("invalid property accessor attributes"))?
                            & 1
                            != 0
                    }
                    Some(DATA_DESCRIPTOR_TAG) => {
                        point
                            .byte(1)?
                            .filter(|flags| *flags < 7)
                            .ok_or_else(|| corrupt("invalid data descriptor attributes"))?
                            & 2
                            != 0
                    }
                    Some(FUNCTION_METADATA_TAG) => false,
                    Some(_) => true,
                    None => return Err(corrupt("empty own property record")),
                });
                Ok(false)
            },
        )?;
        Ok(enumerable)
    }

    fn checked_own_property(&mut self, key: PointKey) -> Result<Option<OwnProperty>, StoreError> {
        let property = self.read_own_property(key)?;
        if let Some(OwnProperty::Accessor { get, set, .. }) = &property {
            self.check_accessors(get.iter().chain(set.iter()))?;
        }
        Ok(property)
    }

    pub(crate) fn is_extensible(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        self.kind(id)?;
        match self
            .group
            .read_bounded(&object_key(id, EXTENSIBILITY_PREFIX), 1)?
            .as_deref()
        {
            None => Ok(true),
            Some([1]) => Ok(false),
            _ => Err(corrupt("invalid object extensibility record")),
        }
    }

    pub(crate) fn prevent_extensions(&mut self, id: ObjectId) -> Result<(), StoreError> {
        if self.is_extensible(id)? {
            self.stage(&[Change::Put(object_key(id, EXTENSIBILITY_PREFIX), vec![1])])?;
        }
        Ok(())
    }

    pub(crate) fn prototype_override(&mut self, id: ObjectId) -> Result<Option<Value>, StoreError> {
        self.kind(id)?;
        let record = self
            .group
            .read_bounded(&object_key(id, PROTOTYPE_PREFIX), MAX_REFERENCE_BYTES)?;
        let value = record
            .as_deref()
            .map(|record| {
                let value = decode_value_for_profile(record, self.script_profile())?;
                if matches!(value, Value::Native(native) if !matches!(native, Native::ByteOut { .. }))
                    && !is_manifest_native_reference(record)
                {
                    return Err(corrupt("invalid intrinsic prototype encoding"));
                }
                Ok(value)
            })
            .transpose()?;
        if let Some(prototype) = &value {
            self.check_prototype(id, prototype)?;
        }
        Ok(value)
    }

    pub(crate) fn set_prototype_override(
        &mut self,
        id: ObjectId,
        prototype: &Value,
    ) -> Result<(), StoreError> {
        self.kind(id)?;
        self.check_prototype(id, prototype)?;
        self.stage(&[prototype_override_change(id, prototype)])
    }

    pub(crate) fn clear_prototype_override(&mut self, id: ObjectId) -> Result<(), StoreError> {
        self.kind(id)?;
        self.stage(&[Change::Delete(object_key(id, PROTOTYPE_PREFIX))])
    }

    pub(super) fn check_prototype(
        &mut self,
        id: ObjectId,
        prototype: &Value,
    ) -> Result<(), StoreError> {
        match prototype {
            Value::Object(prototype_id) if *prototype_id != id => {
                self.kind(*prototype_id)?;
                Ok(())
            }
            Value::Native(super::Native::ByteOut { identity, .. })
                if *identity != id && self.kind(*identity)? == ObjectKind::Function =>
            {
                Ok(())
            }
            Value::Native(native)
                if self.is_bindings_format()
                    && native.intrinsic_identity().is_some_and(|id| {
                        self.script_profile()
                            .manifest()
                            .intrinsic(id.name())
                            .is_some()
                    }) =>
            {
                Ok(())
            }
            Value::Null => Ok(()),
            _ => Err(corrupt("invalid prototype override")),
        }
    }

    pub(crate) fn define_data_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
        value: &Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, StoreError> {
        let object = self.object(id)?;
        if let Object::String(length) = object {
            if let Some(property) = self.string_exotic_property(id, length, name)? {
                let expected_enumerable = property.enumerable();
                let expected_value = property.into_data().expect("String exotic data property");
                return Ok(!writable
                    && !configurable
                    && enumerable == expected_enumerable
                    && same_value(value, &expected_value));
            }
        }
        let mut extra = None;
        if let super::Object::Array(length) = object {
            if is_length(name) {
                return self.define_array_length(
                    id,
                    length,
                    value,
                    writable,
                    enumerable,
                    configurable,
                );
            }
            if let Some(index) = array_index(name).filter(|index| *index >= length) {
                if !self.array_length_writable(id)? {
                    return Ok(false);
                }
                extra = Some(super::object_change(id, super::Object::Array(index + 1)));
            }
        }
        self.apply_property_patch(
            id,
            property_key(id, name),
            &Patch {
                enumerable: Some(enumerable),
                configurable: Some(configurable),
                kind: PatchKind::Data {
                    value: Some(value.clone()),
                    writable: Some(writable),
                },
            },
            extra,
        )
    }

    fn define_array_length(
        &mut self,
        id: ObjectId,
        old: u32,
        value: &Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, StoreError> {
        if enumerable || configurable {
            return Ok(false);
        }
        let Value::Number(number) = value else {
            return Ok(false);
        };
        if number.fract() != 0.0 || *number < f64::from(old) || *number > f64::from(u32::MAX) {
            return Ok(false);
        }
        let length = *number as u32;
        if !self.array_length_writable(id)? {
            return Ok(!writable && length == old);
        }
        self.write_array_length(id, old, length, writable)?;
        Ok(true)
    }

    // The caller has validated the descriptor and completed any index deletions.
    pub(crate) fn write_array_length(
        &mut self,
        id: ObjectId,
        old: u32,
        length: u32,
        writable: bool,
    ) -> Result<(), StoreError> {
        let mut changes = Vec::new();
        if length != old {
            changes.push(super::object_change(id, super::Object::Array(length)));
        }
        if !writable {
            changes.push(Change::Put(object_key(id, ARRAY_LENGTH_PREFIX), vec![1]));
        }
        if !changes.is_empty() {
            self.stage(&changes)?;
        }
        Ok(())
    }

    pub(super) fn array_length_writable(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        if !self.is_bindings_format() {
            return Ok(true);
        }
        match self
            .group
            .read_bounded(&object_key(id, ARRAY_LENGTH_PREFIX), 1)?
            .as_deref()
        {
            None => Ok(true),
            Some([1]) => Ok(false),
            _ => Err(corrupt("invalid array length descriptor record")),
        }
    }

    pub(crate) fn define_symbol_data_property(
        &mut self,
        id: ObjectId,
        symbol: impl Into<SymbolKey>,
        value: &Value,
        writable: bool,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, StoreError> {
        self.apply_property_patch(
            id,
            symbol_key(id, symbol.into()),
            &Patch {
                enumerable: Some(enumerable),
                configurable: Some(configurable),
                kind: PatchKind::Data {
                    value: Some(value.clone()),
                    writable: Some(writable),
                },
            },
            None,
        )
    }

    pub(crate) fn define_accessor(
        &mut self,
        id: ObjectId,
        name: &[u16],
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, StoreError> {
        // Length and integer-indexed exotic keys require their specialized operations.
        let object = self.object(id)?;
        match object {
            Object::Array(_) if is_length(name) => return Ok(false),
            Object::Uint8Array(_) if array_index(name).is_some() => return Ok(false),
            Object::String(length) if is_length(name) || string_index(name, length).is_some() => {
                return Ok(false);
            }
            _ => {}
        }
        let mut extra = None;
        if let Object::Array(length) = object {
            if let Some(index) = array_index(name).filter(|index| *index >= length) {
                if !self.array_length_writable(id)? {
                    return Ok(false);
                }
                extra = Some(super::object_change(id, super::Object::Array(index + 1)));
            }
        }
        let patch = self.accessor_patch(get, set, enumerable, configurable)?;
        self.apply_property_patch(id, property_key(id, name), &patch, extra)
    }

    pub(crate) fn define_symbol_accessor(
        &mut self,
        id: ObjectId,
        symbol: impl Into<SymbolKey>,
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<bool, StoreError> {
        let patch = self.accessor_patch(get, set, enumerable, configurable)?;
        self.apply_property_patch(id, symbol_key(id, symbol.into()), &patch, None)
    }

    fn accessor_patch(
        &mut self,
        get: Option<Value>,
        set: Option<Value>,
        enumerable: bool,
        configurable: bool,
    ) -> Result<Patch<Value, Callable>, StoreError> {
        self.check_accessors(get.iter().chain(set.iter()))?;
        Ok(Patch {
            enumerable: Some(enumerable),
            configurable: Some(configurable),
            kind: PatchKind::Accessor {
                get: Some(get.map(Callable::from_value)),
                set: Some(set.map(Callable::from_value)),
            },
        })
    }

    fn apply_property_patch(
        &mut self,
        id: ObjectId,
        key: PointKey,
        patch: &Patch<Value, Callable>,
        extra: Option<Change>,
    ) -> Result<bool, StoreError> {
        let extensible = self.is_extensible(id)?;
        let current = self
            .checked_own_property(key.clone())?
            .map(OwnProperty::into_descriptor);
        match descriptors::define(
            current.as_ref(),
            extensible,
            patch,
            &Value::Undefined,
            same_value,
        ) {
            descriptors::Change::Rejected => Ok(false),
            descriptors::Change::Unchanged => Ok(true),
            descriptors::Change::Replace(descriptor) => {
                let record = match descriptor.kind {
                    Property::Data { value, writable } => OwnProperty::encode_data(
                        &value,
                        writable,
                        descriptor.enumerable,
                        descriptor.configurable,
                    ),
                    Property::Accessor { get, set } => OwnProperty::encode_accessor(
                        get.map(Callable::into_value),
                        set.map(Callable::into_value),
                        descriptor.enumerable,
                        descriptor.configurable,
                    ),
                };
                let mut changes = Vec::new();
                if current.is_none() {
                    self.index_new_property(id, &key, &mut changes)?;
                }
                push_own_property(
                    self.script_profile(),
                    &mut changes,
                    key,
                    record,
                    descriptor.enumerable,
                );
                changes.extend(extra);
                self.stage(&changes)?;
                Ok(true)
            }
        }
    }

    pub(crate) fn delete_symbol_property(
        &mut self,
        id: ObjectId,
        symbol: impl Into<SymbolKey>,
    ) -> Result<bool, StoreError> {
        self.kind(id)?;
        self.delete_own_property(id, symbol_key(id, symbol.into()))
    }

    fn put_own_property(
        &mut self,
        id: ObjectId,
        key: PointKey,
        record: Vec<u8>,
        enumerable: bool,
    ) -> Result<(), StoreError> {
        let mut changes = Vec::new();
        if self.is_bindings_format() && self.read_own_property(key.clone())?.is_none() {
            self.index_new_property(id, &key, &mut changes)?;
        }
        push_own_property(self.script_profile(), &mut changes, key, record, enumerable);
        self.stage(&changes)
    }

    fn delete_own_property(&mut self, id: ObjectId, key: PointKey) -> Result<bool, StoreError> {
        if let Some(property) = self.read_own_property(key.clone())? {
            if !property.configurable() {
                return Ok(false);
            }
            let mut changes = Vec::new();
            self.index_deleted_property(id, &key, &mut changes)?;
            if self.script_profile().has_for_in() && key.key[0] == STRING_PROPERTY_PREFIX {
                changes.push(Change::Delete(enumerable_key(key.clone())));
            }
            changes.push(Change::Delete(key));
            self.stage(&changes)?;
        }
        Ok(true)
    }
}

pub(super) fn push_own_property(
    profile: ScriptProfile,
    changes: &mut Vec<Change>,
    key: PointKey,
    record: Vec<u8>,
    enumerable: bool,
) {
    if profile.has_for_in() && key.key[0] == STRING_PROPERTY_PREFIX {
        changes.push(Change::Put(
            enumerable_key(key.clone()),
            vec![u8::from(enumerable)],
        ));
    }
    changes.push(Change::Put(key, record));
}

pub(super) fn enumerable_key(mut key: PointKey) -> PointKey {
    key.key[0] = ENUMERABLE_PREFIX;
    key
}

#[cfg(feature = "checkpoint-transfer")]
pub(super) fn validate_enumerable_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    use crate::store::Space;

    let mut descriptors = 0;
    let mut flags = 0;
    for (key, record) in points.iter().filter(|(key, _)| key.space == Space::Heap) {
        match key.key.first().copied() {
            Some(ENUMERABLE_PREFIX) => {
                if !profile.has_for_in() {
                    // Older formats allow opaque extension points. Only a typed
                    // property projection occupies the new namespace there.
                    if key.key.len() >= 9
                        && (key.key.len() - 9).is_multiple_of(2)
                        && matches!(record.as_slice(), [0 | 1])
                    {
                        return Err(corrupt("own property Enumerable flag requires format 11"));
                    }
                    continue;
                }
                flags += 1;
            }
            Some(STRING_PROPERTY_PREFIX) if profile.has_for_in() => {
                if key.key.len() < 9
                    || (key.key.len() - 9) % 2 != 0
                    || (key.key.len() - 9) / 2 > super::MAX_STRING_UNITS
                    || record.len() > MAX_PROPERTY_BYTES
                {
                    return Err(corrupt("invalid stored string property in transfer"));
                }
                ObjectId::read(&key.key[1..9])?;
                let property = OwnProperty::decode(record, profile)?;
                let flag = points.get(&enumerable_key(key.clone())).map(Vec::as_slice);
                if flag != Some(&[u8::from(property.enumerable())]) {
                    return Err(corrupt(
                        "missing or inconsistent own property Enumerable flag",
                    ));
                }
                descriptors += 1;
            }
            _ => {}
        }
    }
    if descriptors != flags {
        return Err(corrupt("orphaned own property Enumerable flag"));
    }
    Ok(())
}

fn symbol_key(id: ObjectId, symbol: SymbolKey) -> PointKey {
    let symbol = match symbol {
        SymbolKey::WellKnown(symbol) => symbol,
        SymbolKey::Dynamic(symbol) => {
            let mut key = object_key(id, DYNAMIC_SYMBOL_PREFIX);
            key.key.extend(symbol.to_bytes());
            return key;
        }
    };
    if symbol.name() == "species" {
        return species_key(id);
    }
    let mut key = object_key(id, SYMBOL_PREFIX);
    key.key.extend(symbol.name().as_bytes());
    key
}

fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => descriptors::same_number(*left, *right),
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn enumerable_probe_validates_packed_strings_without_decoding_units() {
        let profile = crate::compiler::ScriptProfile::ObjectRestSpread;
        for (prefix, expected) in [
            (&[5][..], true),
            (&[super::FUNCTION_METADATA_TAG, 5][..], false),
            (&[super::DATA_DESCRIPTOR_TAG, 0, 5][..], false),
            (&[super::DATA_DESCRIPTOR_TAG, 2, 5][..], true),
        ] {
            let mut bytes = prefix.to_vec();
            bytes.resize(bytes.len() + super::MAX_VALUE_BYTES - 1, 0xdc);
            assert_eq!(
                super::OwnProperty::probe_enumerable(&bytes, profile).unwrap(),
                expected
            );
            bytes.pop();
            assert!(super::OwnProperty::probe_enumerable(&bytes, profile).is_err());
        }
        assert!(
            super::OwnProperty::probe_enumerable(&[super::DATA_DESCRIPTOR_TAG, 7, 5], profile)
                .is_err()
        );
    }
    use super::*;
    use crate::{
        heap::{BigInt, Native},
        store::{MemoryStore, NextHead, Output, Publication, Store},
    };

    struct ObservedRead<'a, G> {
        group: &'a mut G,
        selected: PointKey,
        copied: usize,
        refused: usize,
    }

    impl<G: StoreGroup> StoreGroup for ObservedRead<'_, G> {
        fn checkpoint_format(&self) -> &str {
            self.group.checkpoint_format()
        }
        fn fail_group(&mut self) {
            self.group.fail_group();
        }
        fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
            self.group.stage_group(changes)
        }
        fn begin_delivery(&mut self) -> Result<(), StoreError> {
            self.group.begin_delivery()
        }
        fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
            self.group.stage(changes, outputs)
        }
        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            assert!(!keys.contains(&self.selected));
            self.group.read(keys)
        }
        fn read_bounded(
            &mut self,
            key: &PointKey,
            limit: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            assert_ne!(key, &self.selected);
            self.group.read_bounded(key, limit)
        }
        fn read_bounded_with_probe(
            &mut self,
            key: &PointKey,
            limit: usize,
            approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
        ) -> Result<PrecopyRead, StoreError> {
            let read = self.group.read_bounded_with_probe(key, limit, approve)?;
            if key == &self.selected {
                match &read {
                    PrecopyRead::Present(body) => self.copied += body.len(),
                    PrecopyRead::Refused => self.refused += 1,
                    PrecopyRead::Missing => panic!("fixture must have a selected point"),
                }
            }
            Ok(read)
        }
        fn finish_delivery(&mut self) -> Result<(), StoreError> {
            self.group.finish_delivery()
        }
        fn discard_delivery(&mut self) -> Result<(), StoreError> {
            self.group.discard_delivery()
        }
        fn discard(self) -> Result<(), StoreError> {
            unreachable!("fixture owns the group")
        }
        fn commit(self, _next: NextHead, _retire: &[String]) -> Publication {
            unreachable!("fixture owns the group")
        }
    }

    struct DescriptorPoint<'a> {
        prefix: &'a [u8],
        len: usize,
    }

    impl PrecopyPoint for DescriptorPoint<'_> {
        fn len(&self) -> usize {
            self.len
        }

        fn byte(&mut self, offset: usize) -> Result<Option<u8>, StoreError> {
            if offset >= self.len {
                return Ok(None);
            }
            Ok(Some(self.prefix[offset]))
        }
    }

    #[test]
    fn descriptor_probe_measures_variable_values_without_visiting_the_body() {
        let profile = ScriptProfile::ObjectDescriptors60;
        for (prefix, width) in [
            (&[DATA_DESCRIPTOR_TAG, 2, 5][..], MAX_VALUE_BYTES),
            (
                &[DATA_DESCRIPTOR_TAG, 2, super::super::value::BIGINT_TAG][..],
                129,
            ),
        ] {
            let mut point = DescriptorPoint {
                prefix,
                len: width + 2,
            };
            let offset = data_offset(&mut point).unwrap();
            let read = DescriptorValueRead::Complete(width);
            assert_eq!(
                precopy_descriptor_width(&mut point, offset, profile, read).unwrap(),
                width
            );
        }
    }

    #[test]
    fn descriptor_probe_counts_canonical_accessor_width_and_missing_sides() {
        let profile = ScriptProfile::ObjectDescriptors60;
        let alias = profile.manifest().intrinsic("Map.prototype.get").unwrap();
        let getter = encode_intrinsic_reference(alias);
        let data = [&[ACCESSOR_TAG, 3, getter.len() as u8], getter.as_slice()].concat();
        let mut point = DescriptorPoint {
            prefix: &data,
            len: data.len(),
        };
        let offset = data_offset(&mut point).unwrap();
        let width = precopy_descriptor_width(
            &mut point,
            offset,
            profile,
            DescriptorValueRead::Complete(3),
        )
        .unwrap();
        assert_eq!(
            width,
            encoded_value_width(&Value::Native(Native::MapGet)) + 1
        );
        assert_eq!(
            precopy_descriptor_width(
                &mut point,
                offset,
                profile,
                DescriptorValueRead::Get(Some(0)),
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn descriptor_probe_refuses_one_short_variable_value_before_a_body_copy() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_object_descriptors_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        let profile = ScriptProfile::ObjectDescriptors60;
        let symbol = profile.manifest().symbol("iterator").unwrap().into();
        let name = [u16::from(b'x')];
        let string = Value::String(vec![0xd800; 65]);
        let mut magnitude = vec![0x80; 65];
        magnitude[0] = 0;
        let bigint = Value::BigInt(BigInt::from_payload(&magnitude).unwrap());
        for value in [string, bigint] {
            for (key, symbol_keyed) in [
                (property_key(object, &name), false),
                (symbol_key(object, symbol), true),
            ] {
                let record = OwnProperty::encode_data(&value, false, true, false);
                heap.put_own_property(object, key.clone(), record.clone(), true)
                    .unwrap();
                let mut observed = ObservedRead {
                    group: heap.group,
                    selected: key,
                    copied: 0,
                    refused: 0,
                };
                let width = encoded_value_width(&value);
                let select = |observed: &mut ObservedRead<'_, _>, limit| {
                    let mut heap = Heap::new(observed);
                    let read = DescriptorValueRead::Complete(limit);
                    let meter = |work| match work {
                        PropertyReadWork::RetainedBytes(width, _) if width > limit => {
                            Err(corrupt("fixture exceeded its retention limit"))
                        }
                        _ => Ok(()),
                    };
                    if symbol_keyed {
                        heap.own_symbol_descriptor_value(object, symbol, read, meter)
                    } else {
                        heap.own_descriptor_value(object, &name, read, meter)
                    }
                };
                let Err(error) = select(&mut observed, width - 1) else {
                    panic!("one short retention limit must refuse the point")
                };
                assert_eq!(error.diagnostic, "fixture exceeded its retention limit");
                assert_eq!((observed.refused, observed.copied), (1, 0));
                assert_eq!(
                    select(&mut observed, width)
                        .unwrap()
                        .and_then(OwnProperty::into_data),
                    Some(value.clone())
                );
                assert_eq!((observed.refused, observed.copied), (1, record.len()));
            }
        }
    }

    #[cfg(feature = "checkpoint-transfer")]
    #[test]
    fn logical_image_requires_exact_enumerable_projections() {
        use std::collections::BTreeMap;

        let id = ObjectId::read(&1_u64.to_be_bytes()).unwrap();
        let name = property_key(id, &[]);
        let flag = enumerable_key(name.clone());
        let descriptor = OwnProperty::encode_data(&Value::Undefined, true, false, true);
        let mut image = BTreeMap::from([(name.clone(), descriptor), (flag.clone(), vec![0])]);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_ok());
        assert!(validate_enumerable_transfer(&image, ScriptProfile::PromiseMethods).is_err());

        image.insert(flag.clone(), vec![1]);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_err());
        image.insert(flag.clone(), vec![0, 0]);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_err());
        image.remove(&flag);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_err());
        image.remove(&name);
        image.insert(flag, vec![0]);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_err());

        let getter = Some(Value::Native(Native::ObjectToString));
        let descriptor = OwnProperty::encode_accessor(getter, None, true, true);
        let image = BTreeMap::from([(name.clone(), descriptor), (enumerable_key(name), vec![1])]);
        assert!(validate_enumerable_transfer(&image, ScriptProfile::ForIn).is_ok());
    }

    #[test]
    fn v2_only_native_is_admitted_in_each_property_record_variant_by_profile() {
        let name = "Array.prototype.values";
        let id = pigiron_intrinsic_manifest::v2::intrinsic(name).unwrap();
        let value = Value::Native(Native::Intrinsic(id));
        for record in [
            encode_value(&value),
            OwnProperty::encode_data(&value, false, false, false),
            OwnProperty::encode_accessor(Some(value), None, false, false),
        ] {
            assert!(OwnProperty::decode(&record, ScriptProfile::Bindings).is_err());
            assert!(OwnProperty::decode(&record, ScriptProfile::Iterators).is_ok());
        }
    }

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
            assert!(OwnProperty::decode(invalid, ScriptProfile::Core).is_err());
        }
    }

    #[test]
    fn bindings_descriptors_use_exact_canonical_records() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bindings_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        let key = [u16::from(b'x')];
        let point = property_key(object, &key);
        assert!(heap
            .define_data_property(object, &key, &Value::Null, true, false, false)
            .unwrap());
        assert_eq!(heap.read(point.clone()).unwrap(), Some(vec![10, 1, 1]));
        assert!(heap
            .define_data_property(object, &key, &Value::Bool(true), false, false, false)
            .unwrap());
        assert_eq!(heap.read(point.clone()).unwrap(), Some(vec![10, 0, 3]));
        assert!(!heap
            .define_data_property(object, &key, &Value::Null, false, false, false)
            .unwrap());
        assert!(!heap.delete_property(object, &key).unwrap());

        let short_key = [u16::from(b'y')];
        assert!(heap
            .define_data_property(object, &short_key, &Value::Undefined, true, true, true)
            .unwrap());
        assert_eq!(
            heap.read(property_key(object, &short_key)).unwrap(),
            Some(vec![0])
        );
        assert!(heap.has_property(object, &short_key).unwrap());
        for invalid in [&[10, 7, 0][..], &[10, 8, 0], &[10, 0], &[10, 0, 0, 0]] {
            assert!(OwnProperty::decode(invalid, ScriptProfile::Bindings).is_err());
        }
        assert!(OwnProperty::decode(&[10, 0, 0], ScriptProfile::Core).is_err());
    }

    #[test]
    fn shape_points_are_sparse_and_own_keys_follow_deletes() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bindings_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let object = heap.allocate(ObjectKind::Ordinary).unwrap();
        let prototype = heap.allocate(ObjectKind::Ordinary).unwrap();
        let species = pigiron_intrinsic_manifest::symbol("species").unwrap();
        let has_instance = pigiron_intrinsic_manifest::symbol("hasInstance").unwrap();
        let symbol_text: Vec<_> = "Symbol.hasInstance".encode_utf16().collect();
        assert_eq!(heap.own_key_count(object).unwrap(), 0);
        assert!(heap.is_extensible(object).unwrap());
        assert!(heap.prototype_override(object).unwrap().is_none());

        heap.set_prototype_override(object, &Value::Object(prototype))
            .unwrap();
        assert_eq!(
            heap.prototype_override(object).unwrap(),
            Some(Value::Object(prototype))
        );
        heap.clear_prototype_override(object).unwrap();
        assert!(heap.prototype_override(object).unwrap().is_none());
        assert!(heap
            .set_prototype_override(object, &Value::Object(object))
            .is_err());

        heap.set_property(object, &symbol_text, &Value::Null)
            .unwrap();
        assert!(heap
            .define_symbol_data_property(object, has_instance, &Value::Undefined, true, true, true)
            .unwrap());
        assert!(heap
            .define_symbol_accessor(object, species, None, None, false, true)
            .unwrap());
        assert_eq!(heap.own_key_count(object).unwrap(), 3);
        assert!(heap.own_keys(object, 2).unwrap().is_none());
        assert_eq!(
            heap.own_keys(object, 3).unwrap().unwrap(),
            [
                super::super::OwnKey::String(symbol_text.clone()),
                super::super::OwnKey::Symbol(has_instance),
                super::super::OwnKey::Symbol(species),
            ]
        );
        assert_eq!(
            heap.get_property(object, &symbol_text).unwrap(),
            Value::Null
        );
        assert!(heap.delete_symbol_property(object, has_instance).unwrap());
        assert!(heap
            .own_symbol_property(object, has_instance)
            .unwrap()
            .is_none());
        assert_eq!(
            heap.own_keys(object, 2).unwrap().unwrap(),
            [
                super::super::OwnKey::String(symbol_text),
                super::super::OwnKey::Symbol(species),
            ]
        );
        heap.prevent_extensions(object).unwrap();
        assert!(!heap
            .define_symbol_data_property(object, has_instance, &Value::Null, true, true, true)
            .unwrap());
        assert!(heap
            .define_symbol_data_property(object, species, &Value::Null, true, true, true)
            .unwrap());
        assert!(!heap.is_extensible(object).unwrap());
    }

    #[test]
    fn prototype_reads_reject_invalid_references() {
        use crate::store::StoreErrorKind;

        for bad in [
            &[0; MAX_REFERENCE_BYTES + 1][..],
            &[6, 0, 0, 0, 0, 0, 0, 0, 7],
            &[1, 0],
            &[7, 1],
            b"\x07\x11IteratorPrototype",
        ] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            group.enable_bindings_format().unwrap();
            group.begin_delivery().unwrap();
            let mut heap = Heap::new(&mut group);
            let object = heap.allocate(ObjectKind::Ordinary).unwrap();
            heap.stage(&[Change::Put(object_key(object, 7), bad.to_vec())])
                .unwrap();
            assert_eq!(
                heap.prototype_override(object).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }

    #[test]
    fn array_length_cannot_grow_after_making_it_nonwritable() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_bindings_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let array = heap.allocate_array(1).unwrap();
        let key = "length".encode_utf16().collect::<Vec<_>>();
        let index = [u16::from(b'1')];
        assert!(heap
            .define_data_property(array, &key, &Value::Number(1.0), false, false, false)
            .unwrap());
        assert!(!heap.own_property(array, &key).unwrap().unwrap().writable());
        assert!(!heap
            .define_data_property(array, &index, &Value::Null, true, true, true)
            .unwrap());
        assert_eq!(heap.get_property(array, &key).unwrap(), Value::Number(1.0));
        assert_eq!(heap.own_key_count(array).unwrap(), 1);
    }
}
