//! Native Map traversal and clear.

use super::{ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult};
use crate::heap::{MapIterationKind, MapIteratorCursor, MapWorkError};

impl From<MapWorkError> for Stop {
    fn from(error: MapWorkError) -> Self {
        match error {
            MapWorkError::Store(error) => Self::Store(error),
            MapWorkError::Fuel => Self::Fuel,
        }
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    fn map_receiver(&mut self, receiver: &Value) -> VmResult<ObjectId> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.checked_kind(*id)? != ObjectKind::Map {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(*id)
    }

    pub(super) fn create_map_iterator(
        &mut self,
        receiver: &Value,
        kind: MapIterationKind,
    ) -> VmResult<Value> {
        let map = self.map_receiver(receiver)?;
        self.charge(1)?;
        Ok(Value::Object(self.heap.allocate_map_iterator(kind, map)?))
    }

    pub(super) fn map_iterator_next(&mut self, receiver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        let kind = self.heap.map_iterator_kind(*id)?.ok_or(Stop::TYPE_ERROR)?;
        let Some(mut cursor) = self.heap.map_iterator_cursor(*id)? else {
            return self.iterator_result(Value::Undefined, true);
        };
        let include_value = !matches!(kind, MapIterationKind::Key);
        let Some((key, value)) = self.map_iteration_step(&mut cursor, include_value)? else {
            self.heap.write_map_iterator_cursor(*id, None)?;
            return self.iterator_result(Value::Undefined, true);
        };

        self.heap.write_map_iterator_cursor(*id, Some(&cursor))?;
        let value = match kind {
            MapIterationKind::Key => key,
            MapIterationKind::Value => value,
            MapIterationKind::Entry => self.iterator_pair(&key, &value)?,
        };
        self.iterator_result(value, false)
    }

    pub(super) fn clear_map(&mut self, receiver: &Value) -> VmResult<Value> {
        let map = self.map_receiver(receiver)?;
        let size = self.heap.map_size(map)?;
        self.charge(size)?;
        self.heap.map_clear(map)?;
        Ok(Value::Undefined)
    }

    pub(super) fn map_for_each(
        &mut self,
        receiver: &Value,
        callback: &Value,
        this_arg: &Value,
    ) -> VmResult<Value> {
        let map = self.map_receiver(receiver)?;
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        let mut cursor = MapIteratorCursor { next: 0, map };
        loop {
            self.charge(1)?;
            let Some((key, value)) = self.map_iteration_step(&mut cursor, true)? else {
                return Ok(Value::Undefined);
            };
            self.charge(1)?;
            self.call(this_arg, callback, &[value, key, Value::Object(map)])?;
        }
    }

    fn map_iteration_step(
        &mut self,
        cursor: &mut MapIteratorCursor,
        include_value: bool,
    ) -> VmResult<Option<(Value, Value)>> {
        let after = cursor.next.checked_sub(1);
        let Some(position) = self.heap.map_successor(cursor.map, after)? else {
            return Ok(None);
        };
        self.charge(1)?;
        let fuel = &mut self.fuel;
        let key_record = self
            .heap
            .metered_map_order_key(position, &mut |work| Self::debit(fuel, work).is_ok())?;
        self.charge_units(key_record.string_units())?;
        let key = key_record.decode()?;
        if let Value::DynamicSymbol(symbol) = key {
            self.validate_dynamic_symbol(symbol)?;
        }
        let value = if include_value {
            let fuel = &mut self.fuel;
            let record = self
                .heap
                .metered_map_order_value(position, &key_record, &mut |work| {
                    Self::debit(fuel, work).is_ok()
                })?;
            self.charge_units(record.string_units())?;
            record.decode()?
        } else {
            Value::Undefined
        };
        // A validated position is strictly below the Map's next ordinal.
        cursor.next = position.ordinal + 1;
        Ok(Some((key, value)))
    }
}
