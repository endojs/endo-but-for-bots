//! Native reflection over the bounded own-key index and virtual shape metadata.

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
        let snapshot = self.own_key_snapshot(source, KeySelection::All, max_keys, max_units)?;
        Ok((
            snapshot.entries.into_iter().map(|(_, key)| key).collect(),
            snapshot.units,
        ))
    }

    pub(super) fn reflect_own_keys(&mut self, target: &Value, names: bool) -> VmResult<Value> {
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
