//! Native Set composition over live order and delivery-local captures.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::{is_object, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};
use crate::heap::{ObjectId, SetBuilder, SetCapture, SetData, SetScratch, SetValueKey};
use crate::vm::{invalid_code, iterators::IteratorRecord, values::truthy};

#[derive(Clone, Copy)]
pub(super) enum SetComposition {
    Difference,
    Intersection,
    Disjoint,
    Subset,
    Superset,
    SymmetricDifference,
    Union,
}

struct SetRecord<'a> {
    object: &'a Value,
    size: f64,
    has: Value,
    keys: Value,
}

/// Compare the exact live count with a nonnegative integral Number or infinity.
fn compare_size(count: u64, advertised: f64) -> Ordering {
    let rounded_count = count as f64;
    match rounded_count.partial_cmp(&advertised) {
        Some(Ordering::Equal) => u128::from(count).cmp(&(rounded_count as u128)),
        Some(order) => order,
        None => unreachable!("validated set-like size"),
    }
}

struct SetDelta {
    excluded: BTreeSet<SetValueKey>,
    append_positions: BTreeMap<SetValueKey, u64>,
    appended: BTreeMap<u64, SetValueKey>,
    next: u64,
    scratch: SetScratch,
}

impl SetDelta {
    fn new(scratch: SetScratch) -> Self {
        Self {
            excluded: BTreeSet::new(),
            append_positions: BTreeMap::new(),
            appended: BTreeMap::new(),
            next: 0,
            scratch,
        }
    }

    fn append_bytes(key: &SetValueKey) -> usize {
        2 * (8 + key.byte_len())
    }

    fn append(&mut self, key: SetValueKey) -> VmResult<()> {
        let position = self.next;
        let next = position
            .checked_add(1)
            .ok_or(Stop::Resource("set-composition-scratch"))?;
        self.scratch.grow(2, Self::append_bytes(&key))?;
        self.append_positions.insert(key.clone(), position);
        self.appended.insert(position, key);
        self.next = next;
        Ok(())
    }

    fn remove(&mut self, key: SetValueKey) -> VmResult<()> {
        if let Some(position) = self.append_positions.remove(&key) {
            self.appended.remove(&position);
            self.scratch.shrink(2, Self::append_bytes(&key));
        } else {
            self.scratch.grow(1, key.byte_len())?;
            self.excluded.insert(key);
        }
        Ok(())
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn compose_set(
        &mut self,
        receiver: &Value,
        other: &Value,
        method: SetComposition,
    ) -> VmResult<Value> {
        use SetComposition::*;

        let receiver = self.set_receiver(receiver)?.id();
        let record = self.set_record(other)?;
        match method {
            Difference => self.with_set_capture(receiver, |vm, capture| {
                vm.charge(1)?; // C
                if compare_size(capture.size(), record.size) == Ordering::Greater {
                    let iterator = vm.set_keys(&record)?;
                    vm.compose_set_delta(receiver, capture, iterator, Difference)
                } else {
                    vm.difference_has(capture, &record)
                }
            }),
            SymmetricDifference | Union => {
                let iterator = self.set_keys(&record)?;
                self.with_set_capture(receiver, |vm, capture| {
                    vm.compose_set_delta(receiver, capture, iterator, method)
                })
            }
            Intersection | Disjoint | Subset | Superset => {
                self.charge(1)?; // C
                let count = self.live_set(receiver)?.size();
                let comparison = compare_size(count, record.size);
                match method {
                    Subset if comparison == Ordering::Greater => Ok(Value::Bool(false)),
                    Superset if comparison == Ordering::Less => Ok(Value::Bool(false)),
                    Subset => self.compare_set_has(receiver, &record, false),
                    Superset => self.compare_set_keys(receiver, &record, false),
                    Disjoint if comparison == Ordering::Greater => {
                        self.compare_set_keys(receiver, &record, true)
                    }
                    Disjoint => self.compare_set_has(receiver, &record, true),
                    Intersection if comparison == Ordering::Greater => {
                        self.intersection_keys(receiver, &record)
                    }
                    Intersection => self.intersection_has(receiver, &record),
                    _ => unreachable!("live-size Set composition"),
                }
            }
        }
    }

    fn live_set(&mut self, receiver: ObjectId) -> VmResult<SetData> {
        self.heap
            .set_data(receiver)?
            .ok_or_else(|| invalid_code("lost branded Set receiver"))
    }

    fn set_record<'v>(&mut self, other: &'v Value) -> VmResult<SetRecord<'v>> {
        self.charge(1)?;
        if !is_object(other) {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let size = self.get_binding_property(other, &PropertyKey::from("size"), true)?;
        self.charge(1)?;
        let size = self.metered_number(&size)?;
        if size.is_nan() {
            return Err(Stop::TYPE_ERROR);
        }
        let size = size.trunc();
        if size < 0.0 {
            return Err(Stop::RANGE_ERROR);
        }
        self.charge(1)?;
        let has = self.get_binding_property(other, &PropertyKey::from("has"), true)?;
        if !self.is_callable(&has)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let keys = self.get_binding_property(other, &PropertyKey::from("keys"), true)?;
        if !self.is_callable(&keys)? {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(SetRecord {
            object: other,
            size,
            has,
            keys,
        })
    }

    fn with_set_capture<T>(
        &mut self,
        receiver: ObjectId,
        run: impl FnOnce(&mut Self, &SetCapture) -> VmResult<T>,
    ) -> VmResult<T> {
        self.charge(1)?; // F
        let live = self.live_set(receiver)?;
        let capture = self.heap.capture_set(live)?;
        let result = run(self, &capture);
        self.heap.release_set_capture(capture);
        result
    }

    fn set_keys(&mut self, record: &SetRecord<'_>) -> VmResult<IteratorRecord> {
        self.charge(1)?; // K
        let iterator = self.call(record.object, &record.keys, &[])?;
        self.get_iterator_direct(iterator)
    }

    fn set_key_step(&mut self, iterator: &mut IteratorRecord) -> VmResult<Option<SetValueKey>> {
        self.charge(1)?; // T
        let Some(value) = self.iterator_step_value(iterator)? else {
            return Ok(None);
        };
        let key = self.encode_set_composition_key(&value)?;
        if let Value::DynamicSymbol(symbol) = value {
            self.validate_dynamic_symbol(symbol)?; // V
        }
        Ok(Some(key))
    }

    fn encode_set_composition_key(&mut self, value: &Value) -> VmResult<SetValueKey> {
        let units = match value {
            Value::String(units) => units.len() as u64,
            _ => 0,
        };
        self.charge(1 + units.div_ceil(16))?; // E
        if let Value::BigInt(bytes) = value {
            self.charge_bigint_width(bytes)?;
        }
        Ok(SetValueKey::encode(value))
    }

    fn set_has_call(&mut self, record: &SetRecord<'_>, element: &Value) -> VmResult<bool> {
        self.charge(1)?; // H
        let result = self.call(record.object, &record.has, std::slice::from_ref(element))?;
        Ok(truthy(&result))
    }

    fn set_order_step(
        &mut self,
        receiver: ObjectId,
        capture: Option<&SetCapture>,
        next: &mut u64,
    ) -> VmResult<Option<Value>> {
        self.charge(1)?; // S
        let position = match capture {
            Some(capture) => self.heap.captured_set_successor(capture, *next)?,
            None => self.heap.set_successor(receiver, *next)?,
        };
        let Some(position) = position else {
            return Ok(None);
        };
        self.charge(1)?; // R
        let fuel = &mut self.fuel;
        let record = self
            .heap
            .metered_set_order_value(position, &mut |work| Self::debit(fuel, work).is_ok())?;
        self.charge_units(record.string_units())?;
        let element = record.decode()?;
        if let Value::DynamicSymbol(symbol) = element {
            self.validate_dynamic_symbol(symbol)?; // V
        }
        *next = position.ordinal + 1;
        Ok(Some(element))
    }

    fn set_builder(&mut self) -> VmResult<SetBuilder> {
        self.charge(1)?; // A
        Ok(self.heap.allocate_set_builder()?)
    }

    fn append_set_builder(&mut self, builder: &mut SetBuilder, key: SetValueKey) -> VmResult<()> {
        self.charge(4)?; // W
        let fuel = &mut self.fuel;
        Ok(builder.metered_append(key, &mut |work| Self::debit(fuel, work).is_ok())?)
    }

    fn finish_set_builder(&mut self, builder: SetBuilder) -> VmResult<Value> {
        Ok(Value::Object(self.heap.install_set_builder(builder)?))
    }

    fn charge_live_set_has(&mut self, receiver: ObjectId, key: &SetValueKey) -> VmResult<bool> {
        self.charge(2)?; // P
        let live = self.live_set(receiver)?;
        let fuel = &mut self.fuel;
        Ok(self
            .heap
            .set_has_data(live, key, &mut |work| Self::debit(fuel, work).is_ok())?)
    }

    fn difference_has(&mut self, capture: &SetCapture, record: &SetRecord<'_>) -> VmResult<Value> {
        let mut builder = self.set_builder()?;
        let mut next = 0;
        while let Some(element) = self.set_order_step(capture.id(), Some(capture), &mut next)? {
            if !self.set_has_call(record, &element)? {
                let key = self.encode_set_composition_key(&element)?;
                self.append_set_builder(&mut builder, key)?;
            }
        }
        self.finish_set_builder(builder)
    }

    fn intersection_has(&mut self, receiver: ObjectId, record: &SetRecord<'_>) -> VmResult<Value> {
        let mut builder = self.set_builder()?;
        let mut next = 0;
        while let Some(element) = self.set_order_step(receiver, None, &mut next)? {
            if self.set_has_call(record, &element)? {
                let key = self.encode_set_composition_key(&element)?;
                self.charge(2)?; // P
                if self.builder_needs_key(&builder, &key)? {
                    self.append_set_builder(&mut builder, key)?;
                }
            }
        }
        self.finish_set_builder(builder)
    }

    fn intersection_keys(&mut self, receiver: ObjectId, record: &SetRecord<'_>) -> VmResult<Value> {
        let mut iterator = self.set_keys(record)?;
        let mut builder = self.set_builder()?;
        while let Some(key) = self.set_key_step(&mut iterator)? {
            if self.charge_live_set_has(receiver, &key)? {
                self.charge(2)?; // P
                if self.builder_needs_key(&builder, &key)? {
                    self.append_set_builder(&mut builder, key)?;
                }
            }
        }
        self.finish_set_builder(builder)
    }

    fn builder_needs_key(&mut self, builder: &SetBuilder, key: &SetValueKey) -> VmResult<bool> {
        if key.bigint_width() != 0 {
            self.charge(key.member_key_width() as u64)?;
        }
        Ok(!builder.has(key))
    }

    fn compare_set_has(
        &mut self,
        receiver: ObjectId,
        record: &SetRecord<'_>,
        stop_on: bool,
    ) -> VmResult<Value> {
        let mut next = 0;
        while let Some(element) = self.set_order_step(receiver, None, &mut next)? {
            if self.set_has_call(record, &element)? == stop_on {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    }

    fn compare_set_keys(
        &mut self,
        receiver: ObjectId,
        record: &SetRecord<'_>,
        stop_on: bool,
    ) -> VmResult<Value> {
        let mut iterator = self.set_keys(record)?;
        while let Some(key) = self.set_key_step(&mut iterator)? {
            if self.charge_live_set_has(receiver, &key)? == stop_on {
                self.charge(1)?; // L
                return self.iterator_close(&mut iterator, Ok(Value::Bool(false)));
            }
        }
        Ok(Value::Bool(true))
    }

    fn compose_set_delta(
        &mut self,
        receiver: ObjectId,
        capture: &SetCapture,
        mut iterator: IteratorRecord,
        method: SetComposition,
    ) -> VmResult<Value> {
        use SetComposition::*;

        let mut delta = SetDelta::new(self.heap.set_scratch());
        while let Some(key) = self.set_key_step(&mut iterator)? {
            self.charge(2)?; // P
            self.charge(key.bigint_width() as u64)?;
            let fuel = &mut self.fuel;
            let present = delta.append_positions.contains_key(&key)
                || (!delta.excluded.contains(&key)
                    && self
                        .heap
                        .metered_captured_set_has(capture, &key, &mut |work| {
                            Self::debit(fuel, work).is_ok()
                        })?);
            let (remove, append) = match method {
                Difference => (present, false),
                Union => (false, !present),
                SymmetricDifference => {
                    let live = self.charge_live_set_has(receiver, &key)?;
                    (present && live, !present && !live)
                }
                _ => unreachable!("snapshot-initialized Set composition"),
            };
            if remove {
                self.charge(2)?; // D
                if !delta.append_positions.contains_key(&key) {
                    self.charge(key.bigint_width() as u64)?;
                }
                delta.remove(key)?;
            } else if append {
                self.charge(2)?; // D
                self.charge((2 * key.bigint_width()) as u64)?;
                delta.append(key)?;
            }
        }
        self.finalize_set_delta(capture, delta)
    }

    fn finalize_set_delta(&mut self, capture: &SetCapture, mut delta: SetDelta) -> VmResult<Value> {
        let mut builder = self.set_builder()?;
        let mut next = 0;
        while let Some(element) = self.set_order_step(capture.id(), Some(capture), &mut next)? {
            let key = self.encode_set_composition_key(&element)?;
            self.charge(2)?; // P
            self.charge(key.bigint_width() as u64)?;
            if !delta.excluded.contains(&key) {
                self.append_set_builder(&mut builder, key)?;
            }
        }
        loop {
            self.charge(1)?; // S
            let Some(entry) = delta.appended.first_entry() else {
                break;
            };
            self.charge(1)?; // R
            self.charge_units(entry.get().string_units())?;
            let (_, key) = entry.remove_entry();
            let bytes = SetDelta::append_bytes(&key);
            delta.append_positions.remove(&key);
            self.append_set_builder(&mut builder, key)?;
            delta.scratch.shrink(2, bytes);
        }
        self.finish_set_builder(builder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertised_size_comparison_preserves_exact_live_count() {
        assert_eq!(compare_size(0, -0.0), Ordering::Equal);
        assert_eq!(compare_size(0, 1.0), Ordering::Less);
        assert_eq!(
            compare_size((1 << 53) + 1, (1u64 << 53) as f64),
            Ordering::Greater
        );
        assert_eq!(
            compare_size((1 << 53) + 3, ((1u64 << 53) + 4) as f64),
            Ordering::Less
        );
        assert_eq!(compare_size(u64::MAX, (1u128 << 64) as f64), Ordering::Less);
        assert_eq!(compare_size(u64::MAX, f64::MAX), Ordering::Less);
        assert_eq!(compare_size(u64::MAX, f64::INFINITY), Ordering::Less);
    }
}
