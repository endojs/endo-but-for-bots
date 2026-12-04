//! Durable, independently addressable Symbol records for profile 19.

#[cfg(any(feature = "checkpoint-transfer", test))]
use std::collections::BTreeMap;

#[cfg(any(feature = "checkpoint-transfer", test))]
use super::object_key;

use super::{
    corrupt, decode_value_for_profile, encode_value, u32_record, DynamicSymbolId, Heap, Object,
    ObjectId, Value, MAX_STRING_UNITS,
};
use crate::{
    compiler::ScriptProfile,
    store::{Change, PointKey, Space, StoreError, StoreGroup},
};

pub(super) const WRAPPER_TAG: u8 = 0x11;
pub(super) const COUNTER: &[u8] = b"script-symbol";
pub(super) const META: &[u8] = b"script-symbol-meta/";
pub(crate) const SYMBOL_META_BYTES: usize = 5;
pub(super) const TEXT: &[u8] = b"script-symbol-text/";
pub(crate) const REGISTRY: &[u8] = b"script-symbol-registry/";
pub(super) const WRAPPER: &[u8] = b"script-symbol-wrapper/";
const MAX_SLOT_BYTES: usize = 1 + super::value::MAX_MANIFEST_NAME_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SymbolKind {
    FreshAbsent = 0,
    FreshPresent = 1,
    Registered = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SymbolMeta {
    pub(crate) kind: SymbolKind,
    pub(crate) code_units: u32,
}

impl SymbolMeta {
    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        let (kind, count) = record
            .split_first()
            .ok_or_else(|| corrupt("empty Symbol metadata"))?;
        let kind = match kind {
            0 => SymbolKind::FreshAbsent,
            1 => SymbolKind::FreshPresent,
            2 => SymbolKind::Registered,
            _ => return Err(corrupt("invalid Symbol metadata kind")),
        };
        let code_units = u32_record(count)?;
        if code_units as usize > MAX_STRING_UNITS
            || (kind == SymbolKind::FreshAbsent && code_units != 0)
        {
            return Err(corrupt("invalid Symbol metadata length"));
        }
        Ok(Self { kind, code_units })
    }

    pub(crate) fn width(self) -> usize {
        self.code_units as usize * 2
    }
}

pub(crate) fn counter_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: COUNTER.to_vec(),
    }
}

fn execution_key(prefix: &[u8], suffix: impl IntoIterator<Item = u8>) -> PointKey {
    let mut key = prefix.to_vec();
    key.extend(suffix);
    PointKey {
        space: Space::Execution,
        key,
    }
}

pub(crate) fn symbol_metadata_key(id: DynamicSymbolId) -> PointKey {
    execution_key(META, id.to_bytes())
}

pub(crate) fn symbol_text_key(id: DynamicSymbolId) -> PointKey {
    execution_key(TEXT, id.to_bytes())
}

#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "native-sqlite",
    feature = "gc-queries"
))]
pub(crate) fn symbol_registry_key(text: &[u8]) -> PointKey {
    execution_key(REGISTRY, text.iter().copied())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn dirty_symbol_id(key: &[u8]) -> Option<DynamicSymbolId> {
    let id = key.strip_prefix(META).or_else(|| key.strip_prefix(TEXT))?;
    DynamicSymbolId::read(id).ok()
}

pub(super) fn symbol_wrapper_key(id: ObjectId) -> PointKey {
    execution_key(WRAPPER, id.to_bytes())
}

fn utf16_bytes(units: &[u16]) -> impl Iterator<Item = u8> + '_ {
    units.iter().flat_map(|unit| unit.to_be_bytes())
}

pub(super) fn wrapper_slot(record: &[u8], profile: ScriptProfile) -> Result<Value, StoreError> {
    if record.len() > MAX_SLOT_BYTES {
        return Err(corrupt("oversized SymbolData"));
    }
    match decode_value_for_profile(record, profile)? {
        value @ (Value::Symbol(_) | Value::DynamicSymbol(_)) => Ok(value),
        _ => Err(corrupt("invalid SymbolData")),
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn is_bare_ordinary(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::Ordinary))
    }

    pub(crate) fn symbol_meta(&mut self, id: DynamicSymbolId) -> Result<SymbolMeta, StoreError> {
        self.require_guest_symbols()?;
        SymbolMeta::decode(
            &self
                .group
                .read_bounded(&symbol_metadata_key(id), SYMBOL_META_BYTES)?
                .ok_or_else(|| corrupt("missing Symbol metadata"))?,
        )
    }

    pub(crate) fn symbol_text(
        &mut self,
        id: DynamicSymbolId,
        meta: SymbolMeta,
    ) -> Result<Option<Vec<u16>>, StoreError> {
        self.require_guest_symbols()?;
        if meta.kind == SymbolKind::FreshAbsent {
            return Ok(None);
        }
        let bytes = self
            .group
            .read_bounded(&symbol_text_key(id), meta.width())?
            .filter(|text| text.len() == meta.width())
            .ok_or_else(|| corrupt("missing or malformed Symbol text"))?;
        Ok(Some(
            bytes
                .chunks_exact(2)
                .map(|word| u16::from_be_bytes([word[0], word[1]]))
                .collect(),
        ))
    }

    pub(crate) fn symbol_lookup(
        &mut self,
        spelling: &[u16],
    ) -> Result<Option<DynamicSymbolId>, StoreError> {
        self.require_guest_symbols()?;
        if spelling.len() > MAX_STRING_UNITS {
            return Err(corrupt("oversized Symbol registry key"));
        }
        self.group
            .read_bounded(&execution_key(REGISTRY, utf16_bytes(spelling)), 8)?
            .as_deref()
            .map(DynamicSymbolId::read)
            .transpose()
    }

    pub(crate) fn symbol_next_id(&mut self) -> Result<Option<DynamicSymbolId>, StoreError> {
        self.require_guest_symbols()?;
        let last = self
            .group
            .read_bounded(&counter_key(), 8)?
            .as_deref()
            .map(DynamicSymbolId::read)
            .transpose()?;
        Ok(last
            .map_or(0, DynamicSymbolId::get)
            .checked_add(1)
            .and_then(DynamicSymbolId::new))
    }

    pub(crate) fn check_symbol_meta_absent(
        &mut self,
        id: DynamicSymbolId,
    ) -> Result<(), StoreError> {
        self.check_symbol_absent(META, id)
    }

    pub(crate) fn check_symbol_text_absent(
        &mut self,
        id: DynamicSymbolId,
    ) -> Result<(), StoreError> {
        self.check_symbol_absent(TEXT, id)
    }

    fn check_symbol_absent(
        &mut self,
        prefix: &[u8],
        id: DynamicSymbolId,
    ) -> Result<(), StoreError> {
        self.require_guest_symbols()?;
        if self
            .group
            .read_bounded(&execution_key(prefix, id.to_bytes()), 0)?
            .is_some()
        {
            return Err(corrupt("Symbol allocation would overwrite a record"));
        }
        Ok(())
    }

    /// Publish the prepared ID and, for a registration, the previously checked forward miss.
    /// Callers must complete all debits first and run no guest work between preparation and staging.
    pub(crate) fn publish_symbol(
        &mut self,
        id: DynamicSymbolId,
        text: Option<&[u16]>,
        registered: bool,
    ) -> Result<(), StoreError> {
        self.require_guest_symbols()?;
        let (kind, units) = match (registered, text) {
            (true, Some(units)) => (SymbolKind::Registered, units),
            (false, Some(units)) => (SymbolKind::FreshPresent, units),
            (false, None) => (SymbolKind::FreshAbsent, &[][..]),
            (true, None) => return Err(corrupt("registered Symbol missing spelling")),
        };
        if units.len() > MAX_STRING_UNITS {
            return Err(corrupt("oversized Symbol text"));
        }
        let mut meta = vec![kind as u8];
        meta.extend((units.len() as u32).to_be_bytes());
        let mut changes = vec![
            Change::Put(counter_key(), id.to_bytes().to_vec()),
            Change::Put(symbol_metadata_key(id), meta),
        ];
        if let Some(text) = text {
            changes.push(Change::Put(
                symbol_text_key(id),
                utf16_bytes(text).collect(),
            ));
        }
        if registered {
            changes.push(Change::Put(
                execution_key(REGISTRY, utf16_bytes(units)),
                id.to_bytes().to_vec(),
            ));
        }
        self.group.stage(&changes, &[])
    }

    pub(crate) fn allocate_symbol_wrapper(&mut self, value: Value) -> Result<ObjectId, StoreError> {
        self.require_guest_symbols()?;
        if !matches!(value, Value::Symbol(_) | Value::DynamicSymbol(_)) {
            return Err(corrupt("invalid Symbol wrapper allocation"));
        }
        self.allocate_object_with(Object::SymbolWrapper, |id| {
            vec![Change::Put(symbol_wrapper_key(id), encode_value(&value))]
        })
    }

    pub(crate) fn symbol_wrapper_slot(&mut self, id: ObjectId) -> Result<Value, StoreError> {
        self.require_guest_symbols()?;
        let record = self
            .group
            .read_bounded(&symbol_wrapper_key(id), MAX_SLOT_BYTES)?
            .ok_or_else(|| corrupt("missing SymbolData"))?;
        wrapper_slot(&record, self.script_profile())
    }

    fn require_guest_symbols(&self) -> Result<(), StoreError> {
        if self.script_profile().has_guest_symbols() {
            Ok(())
        } else {
            Err(corrupt("Symbol record requires checkpoint format 19"))
        }
    }
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(crate) fn validate_value_reference(
    points: &BTreeMap<PointKey, Vec<u8>>,
    value: &Value,
) -> Result<(), StoreError> {
    if let Value::DynamicSymbol(id) = value {
        if !points.contains_key(&symbol_metadata_key(*id)) {
            return Err(corrupt("missing dynamic Symbol metadata in transfer"));
        }
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
fn validate_encoded_reference(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    data: &[u8],
) -> Result<(), StoreError> {
    if super::value::is_profiled_transfer_reference(data, profile) {
        validate_passive_reference(points, profile, &decode_value_for_profile(data, profile)?)?;
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(super) fn validate_passive_reference(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    value: &Value,
) -> Result<(), StoreError> {
    if profile.has_proxy() {
        super::for_in::validate_transfer_object(points, value, profile)
    } else {
        validate_value_reference(points, value)
    }
}

#[cfg(any(feature = "checkpoint-transfer", test))]
fn validate_passive_value(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    point: &PointKey,
    data: &[u8],
) -> Result<(), StoreError> {
    // These are Value-bearing fields of typed records. Never scan arbitrary
    // strings, byte buffers, or complete records for a byte matching a Value tag.
    let key = point.key.as_slice();
    if point.space == Space::Root && key.starts_with(b"heap:") {
        return validate_encoded_reference(points, profile, data);
    }
    if point.space == Space::Heap && key.len() >= 9 {
        if matches!(key[0], 2 | 6 | 8 | super::property::DYNAMIC_SYMBOL_PREFIX) {
            return super::property::validate_descriptor_references(points, profile, data);
        }
        if key.len() == 9 {
            let object_only_value = match key[0] {
                7 => Some(data),
                17 if data.first() == Some(&1) => data.get(9..),
                _ => None,
            };
            if let Some(value) = object_only_value {
                if matches!(
                    value.first(),
                    Some(&super::value::DYNAMIC_SYMBOL_TAG | &super::value::BIGINT_TAG)
                ) {
                    return Err(corrupt("primitive in an object-only transfer field"));
                }
                validate_encoded_reference(points, profile, value)?;
            }
        }
    }
    if point.space != Space::Execution {
        return Ok(());
    }
    if key.starts_with(super::promise::VALUE_PREFIX) || key.starts_with(b"script-arrow-this/") {
        validate_encoded_reference(points, profile, data)?;
    } else if key.starts_with(b"script-lexical/") || key.starts_with(b"script-scope/") {
        match data {
            [2 | 3, value @ ..] if !value.is_empty() => {
                validate_encoded_reference(points, profile, value)?;
            }
            [0 | 1] => (),
            _ if profile.supports_bigint_primitive() => {
                return Err(corrupt("invalid lexical cell framing in transfer"));
            }
            _ => (),
        }
    } else if key.starts_with(b"script-async-value/")
        || key.starts_with(b"script-generator-value/")
        || key.starts_with(b"script-async-generator-value/")
    {
        let value = match data {
            [1, value @ ..] => value,
            _ => data,
        };
        validate_encoded_reference(points, profile, value)?;
    } else if key.starts_with(b"script-async-pending/")
        || key.starts_with(b"script-generator-pending/")
        || key.starts_with(b"script-async-generator-pending/")
        || key.starts_with(super::continuation::ASYNC_CLOSE_PREFIX)
        || key.starts_with(b"script-async-generator-close/")
    {
        if let Some([1, value @ ..]) = data.get(super::continuation::PENDING_PREFIX_BYTES..) {
            validate_encoded_reference(points, profile, value)?;
        }
    } else if key.starts_with(b"script-async-generator-request/") {
        if let Some(value) = data.get(9..) {
            validate_encoded_reference(points, profile, value)?;
        }
    } else if key.starts_with(b"script-generator-delegate/") {
        validate_iterator_references(points, profile, data)?;
    } else if [
        b"script-async-for-of/".as_slice(),
        b"script-generator-for-of/",
        b"script-async-generator-for-of/",
        b"script-async-binding-iterator/",
        b"script-generator-binding-iterator/",
        b"script-async-generator-binding-iterator/",
        b"script-async-generator-delegate/",
    ]
    .iter()
    .any(|prefix| key.starts_with(prefix))
    {
        if let Some(values) = data.get(5..) {
            validate_iterator_references(points, profile, values)?;
        }
    } else if key.starts_with(super::spread::SPREAD_ENTRY_PREFIX) {
        if let Some(value) = data.get(4..) {
            validate_encoded_reference(points, profile, value)?;
        }
    } else if key.starts_with(super::spread::SPREAD_CALLEE_PREFIX)
        || key.starts_with(super::spread::SPREAD_RECEIVER_PREFIX)
    {
        validate_encoded_reference(points, profile, data)?;
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
fn validate_iterator_references(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    data: &[u8],
) -> Result<(), StoreError> {
    if let Ok((iterator, next)) = super::continuation::generator_delegate_payload(data) {
        if profile.has_proxy() {
            validate_encoded_reference(points, profile, iterator)?;
            validate_encoded_reference(points, profile, next)?;
        }
        if iterator.first() == Some(&super::value::BIGINT_TAG) {
            return Err(corrupt("BigInt in an iterator object transfer field"));
        }
        if next.first() == Some(&super::value::BIGINT_TAG) {
            validate_encoded_reference(points, profile, next)?;
        }
    }
    Ok(())
}

#[cfg(any(feature = "checkpoint-transfer", test))]
pub(crate) fn validate_transfer(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    super::weak::validate_transfer(points, profile)?;
    let watermark = points
        .get(&counter_key())
        .map(|counter| DynamicSymbolId::read(counter))
        .transpose()?;
    if watermark.is_some() && !profile.has_guest_symbols() {
        return Err(corrupt("Symbol allocation in predecessor transfer"));
    }
    for (point, data) in points {
        validate_passive_value(points, profile, point, data)?;
        if profile.has_guest_symbols()
            && point.space == Space::Root
            && point.key.starts_with(b"script-global/")
        {
            let id = ObjectId::read(data)?;
            if points.get(&object_key(id, 1)).map(Vec::as_slice) != Some(&[1]) {
                return Err(corrupt("invalid compartment global in Symbol transfer"));
            }
        }
        if point.space == Space::Heap
            && point.key.first() == Some(&1)
            && data.first() == Some(&WRAPPER_TAG)
        {
            if !profile.has_guest_symbols() || data.as_slice() != [WRAPPER_TAG] {
                return Err(corrupt("invalid Symbol wrapper metadata in transfer"));
            }
            let id = ObjectId::read(&point.key[1..])?;
            if !points.contains_key(&execution_key(WRAPPER, id.to_bytes())) {
                return Err(corrupt("missing SymbolData in transfer"));
            }
        }
        let key = point.key.as_slice();
        if key == COUNTER && point.space != Space::Allocation {
            return Err(corrupt("Symbol allocation counter in wrong namespace"));
        }
        if point.space != Space::Execution {
            if [META, TEXT, REGISTRY, WRAPPER]
                .iter()
                .any(|prefix| key.starts_with(prefix))
            {
                return Err(corrupt("Symbol record in wrong namespace"));
            }
            continue;
        }
        if let Some(id_bytes) = key.strip_prefix(META) {
            let id = DynamicSymbolId::read(id_bytes)?;
            if !profile.has_guest_symbols() || watermark.is_none_or(|last| last < id) {
                return Err(corrupt("Symbol metadata exceeds allocation checkpoint"));
            }
            let meta = SymbolMeta::decode(data)?;
            let text = points.get(&execution_key(TEXT, id.to_bytes()));
            match (meta.kind, text) {
                (SymbolKind::FreshAbsent, None) => (),
                (SymbolKind::FreshPresent, Some(text)) if text.len() == meta.width() => (),
                (SymbolKind::Registered, Some(text)) if text.len() == meta.width() => {
                    let forward = points.get(&execution_key(REGISTRY, text.iter().copied()));
                    if forward.map(Vec::as_slice) != Some(id_bytes) {
                        return Err(corrupt("missing or mismatched Symbol forward point"));
                    }
                }
                _ => return Err(corrupt("invalid Symbol text pairing in transfer")),
            }
        } else if let Some(id_bytes) = key.strip_prefix(TEXT) {
            DynamicSymbolId::read(id_bytes)?;
            if !profile.has_guest_symbols()
                || !points.contains_key(&execution_key(META, id_bytes.iter().copied()))
            {
                return Err(corrupt("orphan Symbol text"));
            }
        } else if let Some(spelling) = key.strip_prefix(REGISTRY) {
            let id = DynamicSymbolId::read(data)?;
            if !profile.has_guest_symbols()
                || spelling.len() % 2 != 0
                || spelling.len() > MAX_STRING_UNITS * 2
            {
                return Err(corrupt("invalid Symbol forward spelling"));
            }
            let meta = points
                .get(&symbol_metadata_key(id))
                .ok_or_else(|| corrupt("orphan Symbol forward point"))?;
            let text = points.get(&execution_key(TEXT, id.to_bytes()));
            if SymbolMeta::decode(meta)?.kind != SymbolKind::Registered
                || text.map(Vec::as_slice) != Some(spelling)
            {
                return Err(corrupt("mismatched Symbol reverse point"));
            }
        } else if let Some(id) = key.strip_prefix(WRAPPER) {
            let id = ObjectId::read(id)?;
            if !profile.has_guest_symbols()
                || points.get(&object_key(id, 1)).map(Vec::as_slice) != Some(&[WRAPPER_TAG])
            {
                return Err(corrupt("orphan SymbolData"));
            }
            validate_value_reference(points, &wrapper_slot(data, profile)?)?;
        }
    }
    #[cfg(feature = "checkpoint-transfer")]
    {
        super::property_index::validate_dynamic_property_transfer(points, profile)?;
        super::indexed_map::validate_profiled_map_transfer(points, profile)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{test_trace::Traced, ObjectKind},
        store::{MemoryStore, Store, StoreErrorKind},
    };

    #[test]
    fn canonical_dynamic_values_are_gated_and_fixed_width() {
        let id = DynamicSymbolId::new(0x0102).unwrap();
        let value = Value::DynamicSymbol(id);
        let bytes = encode_value(&value);
        assert_eq!(bytes, [12, 0, 0, 0, 0, 0, 0, 1, 2]);
        let profile = ScriptProfile::GuestSymbols;
        assert_eq!(decode_value_for_profile(&bytes, profile).unwrap(), value);
        assert!(decode_value_for_profile(&bytes, ScriptProfile::ArrayMethods).is_err());
        assert!(decode_value_for_profile(&[12, 0, 0, 0, 0, 0, 0, 0, 0], profile).is_err());
        assert!(decode_value_for_profile(&bytes[..8], profile).is_err());
    }

    #[test]
    fn allocation_is_atomic_and_retries_the_same_identity() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_guest_symbols_format().unwrap();
        let mut group = Traced::new(group);
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let spelling = [0xd800, 0];
        assert_eq!(heap.symbol_lookup(&spelling).unwrap(), None);
        let id = heap.symbol_next_id().unwrap().unwrap();
        heap.check_symbol_meta_absent(id).unwrap();
        heap.check_symbol_text_absent(id).unwrap();
        heap.publish_symbol(id, Some(&spelling), true).unwrap();
        assert_eq!(group.writes.len(), 1);
        assert_eq!(group.writes[0].len(), 4);
        assert_eq!(
            group.reads,
            [
                (execution_key(REGISTRY, utf16_bytes(&spelling)), 8),
                (counter_key(), 8),
                (execution_key(META, id.to_bytes()), 0),
                (symbol_text_key(id), 0),
            ]
        );
        group.reset();
        let mut heap = Heap::new(&mut group);
        let meta = heap.symbol_meta(id).unwrap();
        assert_eq!(meta.kind, SymbolKind::Registered);
        assert_eq!(heap.symbol_text(id, meta).unwrap(), Some(spelling.to_vec()));
        assert_eq!(
            group.reads,
            [
                (execution_key(META, id.to_bytes()), 5),
                (symbol_text_key(id), 4)
            ]
        );
        group.discard_delivery().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.symbol_lookup(&spelling).unwrap(), None);
        assert_eq!(heap.symbol_next_id().unwrap(), Some(id));
        heap.check_symbol_meta_absent(id).unwrap();
        heap.check_symbol_text_absent(id).unwrap();
        heap.publish_symbol(id, None, false).unwrap();
        let wrapper = heap
            .allocate_symbol_wrapper(Value::DynamicSymbol(id))
            .unwrap();
        assert_eq!(heap.kind(wrapper).unwrap(), ObjectKind::SymbolWrapper);
        assert!(!heap.is_bare_ordinary(wrapper).unwrap());
        assert_eq!(
            heap.symbol_wrapper_slot(wrapper).unwrap(),
            Value::DynamicSymbol(id)
        );
        let meta = heap.symbol_meta(id).unwrap();
        assert_eq!(heap.symbol_text(id, meta).unwrap(), None);
    }

    #[test]
    fn allocation_refuses_existing_empty_text_and_counter_exhaustion() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_guest_symbols_format().unwrap();
        group.begin_delivery().unwrap();
        let id = DynamicSymbolId::new(1).unwrap();
        group
            .stage(&[Change::Put(symbol_text_key(id), vec![])], &[])
            .unwrap();
        let mut heap = Heap::new(&mut group);
        assert_eq!(heap.symbol_next_id().unwrap(), Some(id));
        assert_eq!(
            heap.check_symbol_text_absent(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        group
            .stage(
                &[Change::Put(counter_key(), u64::MAX.to_be_bytes().to_vec())],
                &[],
            )
            .unwrap();
        assert_eq!(Heap::new(&mut group).symbol_next_id().unwrap(), None);
    }

    #[test]
    fn import_rejects_inconsistent_symbol_records_and_passive_refs() {
        let id = DynamicSymbolId::new(2).unwrap();
        let metadata = execution_key(META, id.to_bytes());
        let text = execution_key(TEXT, id.to_bytes());
        let forward = execution_key(REGISTRY, []);
        let wrapper = ObjectId::from_bytes(1u64.to_be_bytes());
        let brand = object_key(wrapper, 1);
        let slot = execution_key(WRAPPER, wrapper.to_bytes());
        let value = encode_value(&Value::DynamicSymbol(id));
        let points = BTreeMap::from([
            (counter_key(), id.to_bytes().to_vec()),
            (metadata.clone(), vec![2, 0, 0, 0, 0]),
            (text.clone(), vec![]),
            (forward.clone(), id.to_bytes().to_vec()),
            (brand.clone(), vec![WRAPPER_TAG]),
            (slot.clone(), value.clone()),
        ]);
        let profile = ScriptProfile::GuestSymbols;
        validate_transfer(&points, profile).unwrap();
        for (key, value) in &points {
            let extension_alone = BTreeMap::from([(key.clone(), value.clone())]);
            assert!(validate_transfer(&extension_alone, ScriptProfile::ArrayMethods).is_err());
        }
        for (key, replacement) in [
            (counter_key(), Some(1u64.to_be_bytes().to_vec())),
            (metadata.clone(), Some(vec![0, 0, 0, 0, 0])),
            (metadata, None),
            (text, None),
            (forward, None),
            (brand, Some(vec![1])),
            (slot, Some(vec![0])),
        ] {
            let mut image = points.clone();
            match replacement {
                Some(data) => {
                    image.insert(key, data);
                }
                None => {
                    image.remove(&key);
                }
            }
            assert!(validate_transfer(&image, profile).is_err());
        }
        let broken_cell = execution_key(b"script-lexical/", b"slot".iter().copied());
        let cell = [vec![2], value].concat();
        assert!(validate_transfer(
            &BTreeMap::from([(broken_cell.clone(), cell.clone())]),
            profile
        )
        .is_err());
        assert!(validate_transfer(
            &BTreeMap::from([(broken_cell, cell)]),
            ScriptProfile::ArrayMethods
        )
        .is_err());
        let forged_global = super::super::compartment_key(1);
        let mut image = points;
        image.insert(forged_global, wrapper.to_bytes().to_vec());
        assert!(validate_transfer(&image, profile).is_err());
    }
}
