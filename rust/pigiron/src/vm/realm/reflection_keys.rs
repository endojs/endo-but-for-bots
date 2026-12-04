//! Native reflection over the bounded own-key index and virtual shape metadata.

use std::collections::LinkedList;

use super::*;
use crate::heap::{array_index, string_index, OwnKey};

const MAX_STORED_SLOTS: usize = 65_537;
pub(in crate::vm) const MAX_RESULT_KEYS: usize = 65_537;
pub(in crate::vm) const MAX_RESULT_UNITS: usize = 1_048_576;

#[derive(Clone, Copy)]
enum KeySelection {
    Names,
    Symbols,
    All,
}

impl KeySelection {
    fn names(self) -> bool {
        !matches!(self, Self::Symbols)
    }

    fn symbols(self) -> bool {
        !matches!(self, Self::Names)
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum KeyOrder {
    Index(u32),
    VirtualLength,
    Ordinal(u64),
    Symbol(u64),
}

struct KeySnapshot {
    entries: Vec<(KeyOrder, PropertyKey)>,
    units: usize,
    max_keys: usize,
    max_units: usize,
}

impl KeySnapshot {
    fn new(max_keys: usize, max_units: usize) -> Self {
        Self {
            entries: Vec::new(),
            units: 0,
            max_keys,
            max_units,
        }
    }

    fn check_additional_keys(&self, count: usize) -> VmResult<()> {
        if self
            .entries
            .len()
            .checked_add(count)
            .is_none_or(|total| total > self.max_keys)
        {
            return Err(Stop::Resource("own-key-result-count"));
        }
        Ok(())
    }

    fn retain_name(
        &mut self,
        order: KeyOrder,
        width: usize,
        virtual_key: bool,
        mut charge: impl FnMut(u64) -> VmResult<()>,
        name: impl FnOnce() -> Vec<u16>,
    ) -> VmResult<()> {
        self.check_additional_keys(1)?;
        let units = self
            .units
            .checked_add(width)
            .filter(|total| *total <= self.max_units)
            .ok_or(Stop::Resource("own-key-result-code-units"))?;
        if virtual_key {
            charge(1)?;
        }
        if width != 0 {
            charge(width.div_ceil(64) as u64)?;
        }
        self.units = units;
        self.entries.push((order, PropertyKey::String(name())));
        Ok(())
    }

    fn retain_symbol(&mut self, ordinal: u64, key: PropertyKey) -> VmResult<()> {
        self.check_additional_keys(1)?;
        self.entries.push((KeyOrder::Symbol(ordinal), key));
        Ok(())
    }

    fn synthesize(
        &mut self,
        indices: u32,
        with_length: bool,
        mut charge: impl FnMut(u64) -> VmResult<()>,
    ) -> VmResult<()> {
        let count = u64::from(indices) + u64::from(with_length);
        let count = usize::try_from(count).map_err(|_| Stop::Resource("own-key-result-count"))?;
        self.check_additional_keys(count)?;
        for index in 0..indices {
            let width = index.checked_ilog10().unwrap_or(0) as usize + 1;
            self.retain_name(KeyOrder::Index(index), width, true, &mut charge, || {
                key_units(&index.to_string())
            })?;
        }
        if with_length {
            self.retain_name(KeyOrder::VirtualLength, 6, true, &mut charge, || {
                key_units("length")
            })?;
        }
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    /// Capture only enumerable own String keys under the current JSON allowance.
    /// No guest call occurs here. The caller adopts returned entries and their units.
    pub(in crate::vm) fn bounded_enumerable_string_key_snapshot(
        &mut self,
        source: &Value,
        max_keys: usize,
        max_units: usize,
        max_live_bytes: usize,
    ) -> VmResult<(Vec<PropertyKey>, usize)> {
        use crate::heap::KeyScanWork;

        self.charge(1)?;
        let mut result = JsonKeys::new(max_keys, max_units, max_live_bytes);
        match source {
            Value::Object(id) => {
                let shape = self.heap.reflection_key_shape(*id)?;
                let scan = self
                    .heap
                    .bounded_key_scan(*id, MAX_STORED_SLOTS)?
                    .ok_or(Stop::Resource("json-own-properties"))?;
                let ordinal_bytes = scan.count * JSON_KEY_ENTRY_BYTES;
                result.check_bytes(ordinal_bytes)?;
                let mut ordinals = Vec::with_capacity(scan.count);
                for position in 0..scan.count {
                    self.charge(1)?;
                    let fuel = &mut self.fuel;
                    let profile = self.profile;
                    let (ordinal, name) = self.heap.bounded_enumerable_slot(
                        *id,
                        &scan,
                        position,
                        &shape,
                        |name| index_key_for_profile(name, profile).is_some(),
                        |work| match work {
                            KeyScanWork::Slot {
                                bytes,
                                units,
                                reverse,
                                enumerable,
                            } => {
                                result.check_bytes(
                                    ordinal_bytes + bytes + 2 * units + reverse + enumerable,
                                )?;
                                Self::debit(fuel, bytes.div_ceil(128) as u64)?;
                                Self::debit(fuel, units.div_ceil(64) as u64)
                            }
                            KeyScanWork::Reverse(bytes) | KeyScanWork::Enumerable(bytes) => {
                                Self::debit(fuel, bytes.div_ceil(128) as u64)?;
                                Self::debit(fuel, 1)
                            }
                        },
                    )?;
                    self.charge(1)?;
                    ordinals.push(Some(ordinal));
                    if let Some(name) = name {
                        let width = name.len();
                        let order =
                            array_index(&name).map_or(KeyOrder::Ordinal(ordinal), KeyOrder::Index);
                        result.retain(
                            order,
                            width,
                            ordinal_bytes,
                            |work| self.charge(work),
                            || name,
                        )?;
                    }
                }
                result.check_bytes(ordinal_bytes * 2)?;
                merge_key_entries(&mut ordinals, |a, b| a <= b, |work| self.charge(work))?;
                if ordinals.windows(2).any(|pair| pair[0] == pair[1]) {
                    return Err(invalid_code("duplicate own key ordinal"));
                }
                drop(ordinals);
                result.synthesize(shape.indices, |work| self.charge(work))?;
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)?;
            }
            Value::Native(native) => {
                if let Some(id) = manifest_identity(*native) {
                    for (ordinal, (key, enumerable)) in
                        self.manifest_descriptor(id)?.own_keys().enumerate()
                    {
                        self.charge(1)?;
                        if let manifest::Key::String(name) = key {
                            if enumerable {
                                let width = name.encode_utf16().count();
                                let order = KeyOrder::Ordinal(ordinal as u64);
                                result.retain(
                                    order,
                                    width,
                                    0,
                                    |work| self.charge(work + width.div_ceil(64) as u64),
                                    || key_units(name),
                                )?;
                            }
                        }
                    }
                }
            }
            _ => {
                return Err(invalid_code(
                    "enumerable String snapshot requires an object",
                ))
            }
        }
        result.finish(|work| self.charge(work))
    }

    fn own_key_snapshot(
        &mut self,
        target: &Value,
        selection: KeySelection,
        max_keys: usize,
        max_units: usize,
    ) -> VmResult<KeySnapshot> {
        let mut snapshot = KeySnapshot::new(max_keys, max_units);
        let names = selection.names();
        let symbols = selection.symbols();
        match target {
            Value::Null | Value::Undefined => return Err(Stop::TYPE_ERROR),
            Value::String(units) if names => {
                let indices = u32::try_from(units.len())
                    .map_err(|_| Stop::Resource("own-key-result-count"))?;
                snapshot.synthesize(indices, true, |work| self.charge(work))?;
            }
            Value::Object(id) => {
                let shape = self.heap.reflection_key_shape(*id)?;
                let fuel = &mut self.fuel;
                let mut charge = |work| Self::debit(fuel, work);
                if !self.heap.scan_stored_own_keys(
                    *id,
                    MAX_STORED_SLOTS,
                    &mut charge,
                    |ordinal, key, charge| match key {
                        OwnKey::String(name) => {
                            if (shape.length && is_key(&name, "length"))
                                || (!shape.integer_indexed
                                    && string_index(&name, shape.indices).is_some())
                            {
                                return Err(invalid_code(
                                    "stored own key collides with a virtual key",
                                ));
                            }
                            // Older typed-array shapes could store shadow records.
                            if !names
                                || (shape.integer_indexed
                                    && index_key_for_profile(&name, self.profile).is_some())
                            {
                                return Ok(());
                            }
                            let order = array_index(&name)
                                .map_or(KeyOrder::Ordinal(ordinal), KeyOrder::Index);
                            snapshot.retain_name(order, name.len(), false, charge, || name)
                        }
                        OwnKey::Symbol(symbol) if symbols => {
                            snapshot.retain_symbol(ordinal, PropertyKey::Symbol(symbol))
                        }
                        OwnKey::DynamicSymbol(symbol) if symbols => {
                            snapshot.retain_symbol(ordinal, PropertyKey::DynamicSymbol(symbol))
                        }
                        _ => Ok(()),
                    },
                )? {
                    return Err(Stop::Resource("own-properties"));
                }
                if names {
                    snapshot.synthesize(shape.indices, shape.length, charge)?;
                }
            }
            Value::Native(Native::ByteOut { identity, tag }) => {
                self.endowment_home(*identity, *tag)?;
            }
            Value::Native(native) => {
                if let Some(id) = manifest_identity(*native) {
                    for (ordinal, (key, _)) in self.manifest_descriptor(id)?.own_keys().enumerate()
                    {
                        self.charge(1)?;
                        match key {
                            manifest::Key::String(name) if names => snapshot.retain_name(
                                KeyOrder::Ordinal(ordinal as u64),
                                name.encode_utf16().count(),
                                false,
                                |work| self.charge(work),
                                || key_units(name),
                            )?,
                            manifest::Key::Symbol(symbol) if symbols => {
                                snapshot
                                    .retain_symbol(ordinal as u64, PropertyKey::Symbol(symbol))?;
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }

        snapshot
            .entries
            .sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        Ok(snapshot)
    }

    pub(in crate::vm) fn copy_key_snapshot(
        &mut self,
        source: &Value,
    ) -> VmResult<Vec<PropertyKey>> {
        let (keys, _) = self.bounded_all_key_snapshot(source, MAX_RESULT_KEYS, MAX_RESULT_UNITS)?;
        Ok(keys)
    }

    pub(in crate::vm) fn bounded_all_key_snapshot(
        &mut self,
        source: &Value,
        max_keys: usize,
        max_units: usize,
    ) -> VmResult<(Vec<PropertyKey>, usize)> {
        if self.is_guest_proxy(source)? {
            return self.with_guest_own_keys(source, |_, keys| {
                if keys.len() > max_keys {
                    return Err(Stop::Resource("own-key-result-count"));
                }
                let units = keys
                    .iter()
                    .map(|key| match key {
                        PropertyKey::String(units) => units.len(),
                        _ => 0,
                    })
                    .sum::<usize>();
                if units > max_units {
                    return Err(Stop::Resource("own-key-result-code-units"));
                }
                Ok((keys, units))
            });
        }
        self.ordinary_bounded_all_key_snapshot(source, max_keys, max_units)
    }

    pub(in crate::vm) fn ordinary_bounded_all_key_snapshot(
        &mut self,
        source: &Value,
        max_keys: usize,
        max_units: usize,
    ) -> VmResult<(Vec<PropertyKey>, usize)> {
        let snapshot = self.own_key_snapshot(source, KeySelection::All, max_keys, max_units)?;
        Ok((
            snapshot.entries.into_iter().map(|(_, key)| key).collect(),
            snapshot.units,
        ))
    }

    pub(super) fn proxy_target_key_snapshot(
        &mut self,
        source: &Value,
        max_keys: usize,
        max_units: usize,
        entry_bytes: usize,
    ) -> VmResult<Vec<PropertyKey>> {
        let mut bytes_left = self.remaining_proxy_scratch();
        let mut snapshot = KeySnapshot::new(max_keys, max_units);
        let Value::Object(id) = source else {
            if let Value::Native(native) = source {
                if let Some(id) = manifest_identity(*native) {
                    for (ordinal, (key, _)) in self.manifest_descriptor(id)?.own_keys().enumerate()
                    {
                        self.charge(1)?;
                        snapshot.check_additional_keys(1)?;
                        match key {
                            manifest::Key::String(name) => {
                                let units = name.encode_utf16().count();
                                if units > max_units - snapshot.units {
                                    return Err(Stop::Resource("proxy-own-keys-units"));
                                }
                                bytes_left = bytes_left
                                    .checked_sub(entry_bytes + 2 * units)
                                    .ok_or(Stop::Resource("proxy-scratch-bytes"))?;
                                snapshot.retain_name(
                                    KeyOrder::Ordinal(ordinal as u64),
                                    units,
                                    false,
                                    |_| Ok(()),
                                    || key_units(name),
                                )?;
                            }
                            manifest::Key::Symbol(symbol) => {
                                let key = PropertyKey::Symbol(symbol);
                                bytes_left = bytes_left
                                    .checked_sub(entry_bytes + key.encoded_width())
                                    .ok_or(Stop::Resource("proxy-scratch-bytes"))?;
                                snapshot.retain_symbol(ordinal as u64, key)?;
                            }
                        }
                    }
                }
            }
            return Ok(snapshot.entries.into_iter().map(|(_, key)| key).collect());
        };
        let shape = self.heap.reflection_key_shape(*id)?;
        let virtual_count = usize::try_from(u64::from(shape.indices) + u64::from(shape.length))
            .map_err(|_| Stop::Resource("proxy-own-keys-entries"))?;
        let array_length = usize::from(self.checked_kind(*id)? == ObjectKind::Array);
        self.charge((virtual_count - array_length) as u64)?;
        let stored_limit = max_keys
            .checked_sub(virtual_count)
            .ok_or(Stop::Resource("proxy-own-keys-entries"))?;
        let scan = self
            .heap
            .bounded_key_scan(*id, stored_limit)?
            .ok_or(Stop::Resource("proxy-own-keys-entries"))?;

        // Apply the inherited ordinary key debits before copying key data.
        self.charge((scan.count + array_length) as u64)?;
        // Check each packed slot before copying its decoded key into the list.
        let mut ordinals = std::collections::BTreeSet::new();
        for position in 0..scan.count {
            let (ordinal, key) =
                self.heap
                    .bounded_own_slot(*id, &scan, position, |units, bytes, packed| {
                        if units > max_units - snapshot.units {
                            return Err(Stop::Resource("proxy-own-keys-units"));
                        }
                        if entry_bytes + bytes + packed > bytes_left {
                            return Err(Stop::Resource("proxy-scratch-bytes"));
                        }
                        Ok(())
                    })?;
            if !ordinals.insert(ordinal) {
                return Err(invalid_code("duplicate own key ordinal"));
            }
            match key {
                OwnKey::String(name) => {
                    if (shape.length && is_key(&name, "length"))
                        || (!shape.integer_indexed && string_index(&name, shape.indices).is_some())
                    {
                        return Err(invalid_code("stored own key collides with a virtual key"));
                    }
                    if shape.integer_indexed && index_key_for_profile(&name, self.profile).is_some()
                    {
                        continue;
                    }
                    let order =
                        array_index(&name).map_or(KeyOrder::Ordinal(ordinal), KeyOrder::Index);
                    bytes_left -= entry_bytes + 2 * name.len();
                    snapshot.retain_name(order, name.len(), false, |_| Ok(()), || name)?;
                }
                OwnKey::Symbol(symbol) => {
                    let key = PropertyKey::Symbol(symbol);
                    bytes_left -= entry_bytes + key.encoded_width();
                    snapshot.retain_symbol(ordinal, key)?;
                }
                OwnKey::DynamicSymbol(symbol) => {
                    let key = PropertyKey::DynamicSymbol(symbol);
                    bytes_left -= entry_bytes + key.encoded_width();
                    snapshot.retain_symbol(ordinal, key)?;
                }
            }
        }

        for index in 0..shape.indices {
            let width = index.checked_ilog10().unwrap_or(0) as usize + 1;
            if width > max_units - snapshot.units {
                return Err(Stop::Resource("proxy-own-keys-units"));
            }
            bytes_left = bytes_left
                .checked_sub(entry_bytes + 2 * width)
                .ok_or(Stop::Resource("proxy-scratch-bytes"))?;
            snapshot.retain_name(
                KeyOrder::Index(index),
                width,
                true,
                |_| Ok(()),
                || key_units(&index.to_string()),
            )?;
        }
        if shape.length {
            if 6 > max_units - snapshot.units {
                return Err(Stop::Resource("proxy-own-keys-units"));
            }
            if entry_bytes + 12 > bytes_left {
                return Err(Stop::Resource("proxy-scratch-bytes"));
            }
            snapshot.retain_name(
                KeyOrder::VirtualLength,
                6,
                true,
                |_| Ok(()),
                || key_units("length"),
            )?;
        }
        snapshot
            .entries
            .sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        Ok(snapshot.entries.into_iter().map(|(_, key)| key).collect())
    }

    pub(super) fn reflect_own_keys(&mut self, target: &Value, names: bool) -> VmResult<Value> {
        if self.is_guest_proxy(target)? {
            return self.with_guest_own_keys(target, |vm, keys| {
                let filtered = keys
                    .into_iter()
                    .filter(|key| matches!(key, PropertyKey::String(_)) == names)
                    .collect();
                vm.key_array(filtered, false)
            });
        }
        if matches!(target, Value::BigInt(_)) && !self.profile.has_bigint_objects() {
            return Err(Stop::UNSUPPORTED);
        }
        let selection = if names {
            KeySelection::Names
        } else {
            KeySelection::Symbols
        };
        let boxed = self.box_reflection_primitive(target)?;
        let snapshot = self.own_key_snapshot(
            boxed.as_ref().unwrap_or(target),
            selection,
            MAX_RESULT_KEYS,
            MAX_RESULT_UNITS,
        )?;
        self.charge(1)?;
        let result = self.heap.allocate_array(snapshot.entries.len() as u32)?;
        for (index, (_, key)) in snapshot.entries.into_iter().enumerate() {
            self.charge(1)?;
            self.validate_dynamic_key(&key)?;
            let key = key.into_value();
            self.heap
                .set_property(result, &key_units(&index.to_string()), &key)?;
        }
        Ok(Value::Object(result))
    }
}

const JSON_KEY_ENTRY_BYTES: usize = 32;

struct JsonKeys {
    entries: LinkedList<(KeyOrder, PropertyKey)>,
    units: usize,
    max_keys: usize,
    max_units: usize,
    max_bytes: usize,
}

impl JsonKeys {
    fn new(max_keys: usize, max_units: usize, max_bytes: usize) -> Self {
        Self {
            entries: LinkedList::new(),
            units: 0,
            max_keys,
            max_units,
            max_bytes,
        }
    }

    fn check_count(&self, additional: usize) -> VmResult<()> {
        if self
            .entries
            .len()
            .checked_add(additional)
            .is_none_or(|count| count > self.max_keys)
        {
            return Err(Stop::Resource("json-key-count"));
        }
        Ok(())
    }

    fn check_bytes(&self, additional: usize) -> VmResult<()> {
        let used = self.entries.len() * JSON_KEY_ENTRY_BYTES + 2 * self.units;
        if used
            .checked_add(additional)
            .is_none_or(|bytes| bytes > self.max_bytes)
        {
            return Err(Stop::Resource("json-live-bytes"));
        }
        Ok(())
    }

    fn retain(
        &mut self,
        order: KeyOrder,
        width: usize,
        temporary: usize,
        mut charge: impl FnMut(u64) -> VmResult<()>,
        name: impl FnOnce() -> Vec<u16>,
    ) -> VmResult<()> {
        self.check_count(1)?;
        let units = self
            .units
            .checked_add(width)
            .filter(|&units| units <= self.max_units)
            .ok_or(Stop::Resource("json-key-code-units"))?;
        self.check_bytes(temporary + JSON_KEY_ENTRY_BYTES + 2 * width)?;
        charge(1)?;
        self.entries.push_back((order, PropertyKey::String(name())));
        self.units = units;
        Ok(())
    }

    fn synthesize(
        &mut self,
        indices: u32,
        mut charge: impl FnMut(u64) -> VmResult<()>,
    ) -> VmResult<()> {
        self.check_count(indices as usize)?;
        for index in 0..indices {
            let width = index.checked_ilog10().unwrap_or(0) as usize + 1;
            self.retain(
                KeyOrder::Index(index),
                width,
                0,
                |work| {
                    charge(work)?;
                    charge(width.div_ceil(64) as u64)
                },
                || {
                    let mut digits = [0u16; 10];
                    let mut number = index;
                    for digit in digits[..width].iter_mut().rev() {
                        *digit = u16::from(b'0') + (number % 10) as u16;
                        number /= 10;
                    }
                    digits[..width].to_vec()
                },
            )?;
        }
        Ok(())
    }

    fn finish(
        self,
        mut charge: impl FnMut(u64) -> VmResult<()>,
    ) -> VmResult<(Vec<PropertyKey>, usize)> {
        self.check_bytes(self.entries.len() * JSON_KEY_ENTRY_BYTES)?;
        let mut entries = self.entries.into_iter().map(Some).collect();
        merge_key_entries(
            &mut entries,
            |a: &(KeyOrder, PropertyKey), b| a.0 <= b.0,
            &mut charge,
        )?;
        Ok((
            entries.into_iter().flatten().map(|(_, key)| key).collect(),
            self.units,
        ))
    }
}

// Only fixed-width ordering records move during a pass. Names stay in their owned buffers.
fn merge_key_entries<T>(
    entries: &mut Vec<Option<T>>,
    before: impl Fn(&T, &T) -> bool,
    mut charge: impl FnMut(u64) -> VmResult<()>,
) -> VmResult<()> {
    let count = entries.len();
    if count < 2 {
        return Ok(());
    }
    let mut scratch = Vec::new();
    let mut width = 1;
    while width < count {
        charge(count as u64)?;
        if width == 1 {
            scratch.reserve_exact(count);
        }
        for start in (0..count).step_by(2 * width) {
            let mid = (start + width).min(count);
            let end = (mid + width).min(count);
            let mut left = start;
            let mut right = mid;
            while left < mid && right < end {
                let source = if before(
                    entries[left].as_ref().unwrap(),
                    entries[right].as_ref().unwrap(),
                ) {
                    let next = left;
                    left += 1;
                    next
                } else {
                    let next = right;
                    right += 1;
                    next
                };
                scratch.push(entries[source].take());
            }
            scratch.extend(entries[left..mid].iter_mut().map(Option::take));
            scratch.extend(entries[right..end].iter_mut().map(Option::take));
        }
        entries.clear();
        std::mem::swap(entries, &mut scratch);
        width *= 2;
    }
    Ok(())
}

#[cfg(test)]
mod json_tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        store::{MemoryStore, Store},
        vm::{
            compartment_global, promises::ActiveScript, provision_compartment, Frame,
            FuelAccounting,
        },
    };

    fn scratch(probe: impl FnOnce(&mut Vm<'_, <MemoryStore as Store>::Group<'_>>)) {
        const PROFILE: ScriptProfile = ScriptProfile::ObjectDescriptors60;
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision_compartment(&mut group, 1, &[], PROFILE).unwrap();
        let global = compartment_global(&mut group, 1).unwrap().unwrap();
        group.begin_delivery().unwrap();
        probe(&mut Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(1, global, Value::Undefined, None, Vec::new()),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: PROFILE.schedule(),
                initial: 1_000,
                consumed: 0,
                remaining: 1_000,
            },
            profile: PROFILE,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        });
    }

    #[test]
    fn json_snapshot_rejects_slot_copy_with_a_small_live_byte_allowance() {
        scratch(|vm| {
            let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let source = Value::Object(object);
            let name = vec![0xd800; 256];
            vm.heap.set_property(object, &name, &Value::Null).unwrap();
            assert!(matches!(
                vm.bounded_enumerable_string_key_snapshot(&source, 3, 512, 64),
                Err(Stop::Resource("json-live-bytes"))
            ));
            assert_eq!(vm.fuel.consumed, 2, "only shape and slot probes may run");
            let (keys, units) = vm
                .bounded_enumerable_string_key_snapshot(&source, 3, 512, 4_096)
                .unwrap();
            assert!(keys == [PropertyKey::String(name)]);
            assert_eq!(units, 256);
        });
    }

    #[test]
    fn json_snapshot_uses_ordered_enumerable_own_strings_and_virtual_indices() {
        scratch(|vm| {
            let object = vm.heap.allocate_uint8_array(2).unwrap();
            let source = Value::Object(object);
            for name in ["z", "first", "second"] {
                vm.heap
                    .set_property(object, &key_units(name), &Value::Null)
                    .unwrap();
            }
            assert!(vm
                .heap
                .define_data_property(
                    object,
                    &key_units("hidden"),
                    &Value::Null,
                    true,
                    false,
                    true
                )
                .unwrap());
            let tag = vm.profile.manifest().symbol("toStringTag").unwrap();
            assert!(vm
                .heap
                .define_symbol_data_property(object, tag, &Value::Null, true, true, true)
                .unwrap());
            let (keys, units) = vm
                .bounded_enumerable_string_key_snapshot(&source, 5, 20, 1_024)
                .unwrap();
            assert!(keys == ["0", "1", "z", "first", "second"].map(PropertyKey::from));
            assert_eq!(units, 14);
            assert!(matches!(
                vm.bounded_enumerable_string_key_snapshot(&source, 4, 20, 1_024),
                Err(Stop::Resource("json-key-count"))
            ));
        });
    }

    #[test]
    fn json_writeback_is_boolean_without_conflating_an_abrupt_conversion() {
        scratch(|vm| {
            let object = vm.heap.allocate(ObjectKind::Ordinary).unwrap();
            let target = Value::Object(object);
            let key = PropertyKey::from("x");
            let name = key_units("x");
            let old = Value::String(vec![0xdfff; 65_536]);
            vm.heap.set_property(object, &name, &old).unwrap();
            assert!(matches!(
                vm.try_define_own_data_property(&target, &key, &Value::Bool(true), 20),
                Err(Stop::Resource("json-live-bytes"))
            ));
            assert!(vm
                .try_define_own_data_property(&target, &key, &Value::Bool(true), 40)
                .unwrap());
            assert!(matches!(
                vm.heap
                    .own_property(object, &name)
                    .unwrap()
                    .and_then(OwnProperty::into_data),
                Some(Value::Bool(true))
            ));
            // A long moved key must be preflighted even though the deleted key is short.
            let moved = vec![0xd800; 1024];
            vm.heap.set_property(object, &moved, &Value::Null).unwrap();
            assert!(matches!(
                vm.try_delete_binding_property(&target, &key, 256),
                Err(Stop::Resource("json-live-bytes"))
            ));
            assert!(vm
                .try_delete_binding_property(&target, &key, 8_192)
                .unwrap());
            assert!(vm.heap.own_property(object, &name).unwrap().is_none());
            assert!(vm.heap.own_property(object, &moved).unwrap().is_some());
            assert!(vm
                .heap
                .define_data_property(object, &name, &old, false, true, false)
                .unwrap());
            assert!(!vm
                .try_define_own_data_property(&target, &key, &Value::Null, 40)
                .unwrap());
            assert!(!vm.try_delete_binding_property(&target, &key, 40).unwrap());

            let bytes = Value::Object(vm.heap.allocate_uint8_array(1).unwrap());
            let tag = Value::Symbol(vm.profile.manifest().symbol("toStringTag").unwrap());
            let in_bounds = PropertyKey::from("0");
            let out_of_bounds = PropertyKey::from("1");
            assert!(!vm
                .try_define_own_data_property(&bytes, &out_of_bounds, &tag, 0)
                .unwrap());
            assert!(matches!(
                vm.try_define_own_data_property(&bytes, &in_bounds, &tag, 0),
                Err(Stop::Abrupt(crate::vm::GuestError::TypeError))
            ));
            assert!(!vm
                .try_delete_binding_property(&bytes, &in_bounds, 0)
                .unwrap());
            assert!(vm
                .try_delete_binding_property(&bytes, &out_of_bounds, 0)
                .unwrap());
        });
    }
}
