//! String conversion, boxing, iteration and virtual primitive String descriptors.

use super::{
    is_key, is_object, ObjectKind, OwnProperty, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult,
};
use crate::{
    heap::{string_index, string_index_descriptor, string_length_descriptor},
    vm::{
        math::to_uint32,
        native::{argument, integer_or_infinity, relative_index},
        MAX_STRING_UNITS,
    },
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn create_string_iterator(&mut self, receiver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        if matches!(receiver, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        let units = self.string_argument(std::slice::from_ref(receiver))?;
        if units.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge_units(units.len())?;
        self.charge(1)?;
        Ok(Value::Object(self.heap.allocate_string_iterator(&units)?))
    }

    pub(super) fn string_iterator_next(&mut self, receiver: &Value) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.checked_kind(*id)? != ObjectKind::StringIterator {
            return Err(Stop::TYPE_ERROR);
        }
        match self.heap.string_iterator_next(*id)? {
            Some(units) => self.iterator_result(Value::String(units), false),
            None => self.iterator_result(Value::Undefined, true),
        }
    }

    pub(in crate::vm) fn box_string(&mut self, units: &[u16]) -> VmResult<Value> {
        if units.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge(1)?;
        self.charge_units(units.len())?;
        Ok(Value::Object(self.heap.allocate_string_object(units)?))
    }

    fn string_argument(&mut self, args: &[Value]) -> VmResult<Vec<u16>> {
        let Some(input) = args.first() else {
            return Ok(Vec::new());
        };
        let value = self.primitive(input, true)?;
        self.string(&value)
    }

    pub(super) fn string_call(&mut self, args: &[Value]) -> VmResult<Value> {
        if self.profile.has_guest_symbols() {
            if let Some(value @ (Value::Symbol(_) | Value::DynamicSymbol(_))) = args.first() {
                return self.symbol_descriptive_string(value);
            }
        }
        if let Some(Value::Symbol(id)) = args.first() {
            return Ok(Value::from(
                format!("Symbol(Symbol.{})", id.name()).as_str(),
            ));
        }
        self.string_argument(args).map(Value::String)
    }

    pub(super) fn string_from_char_code(&mut self, args: &[Value]) -> VmResult<Value> {
        // Guest call paths already validate their argument lists.
        if args.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        let mut units = Vec::new();
        for value in args {
            let number = self.metered_number(value)?;
            // Reducing modulo 2^32 preserves the low 16 bits of the integer.
            units.push(to_uint32(number) as u16);
        }
        Ok(Value::String(units))
    }

    // req: STRFCP-CALL-1, STRFCP-ENCODE-1, STRFCP-REENTER-1, STRFCP-WORK-1
    pub(super) fn string_from_code_point(&mut self, args: &[Value]) -> VmResult<Value> {
        let mut units = Vec::new();
        for value in args {
            let point = self.metered_number(value)?;
            if !(0.0..=f64::from(0x10_ffff)).contains(&point) || point != point.trunc() {
                return Err(Stop::RANGE_ERROR);
            }
            let point = point as u32;
            let width = if point <= 0xffff { 1 } else { 2 };
            if width > MAX_STRING_UNITS - units.len() {
                return Err(Stop::Resource("string-code-units"));
            }
            if width == 1 {
                units.push(point as u16);
            } else {
                let offset = point - 0x1_0000;
                units.extend([
                    0xd800 + (offset >> 10) as u16,
                    0xdc00 + (offset & 0x3ff) as u16,
                ]);
            }
        }
        Ok(Value::String(units))
    }

    // req: STRCCA-CALL-1, STRCCA-REENTER-1, STRCCA-FUEL-1
    fn string_method_receiver(&mut self, receiver: &Value) -> VmResult<Vec<u16>> {
        if matches!(receiver, Value::Null | Value::Undefined) {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let primitive = self.primitive(receiver, true)?;
        if matches!(&*primitive, Value::String(units) if units.len() > MAX_STRING_UNITS) {
            return Err(Stop::Resource("string-code-units"));
        }
        self.string(&primitive)
    }

    // req: STRCCA-INDEX-1
    pub(super) fn string_char_code_at(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let units = self.string_method_receiver(receiver)?;
        let position = integer_or_infinity(self.metered_number(argument(args, 0))?);
        let length = f64::from(units.len() as u32);
        if position < 0.0 || position >= length {
            return Ok(Value::Number(f64::NAN));
        }
        Ok(Value::Number(f64::from(units[position as usize])))
    }

    pub(super) fn string_slice(&mut self, receiver: &Value, args: &[Value]) -> VmResult<Value> {
        let units = self.string_method_receiver(receiver)?;
        // Other primitive spellings are shorter than the checked String limit.
        let length = units.len() as u32;
        let start = relative_index(self.metered_number(argument(args, 0))?, length);
        let end = match argument(args, 1) {
            Value::Undefined => length,
            value => relative_index(self.metered_number(value)?, length),
        }
        .max(start);
        let selection = &units[start as usize..end as usize];
        self.charge_units(selection.len())?;
        Ok(Value::String(selection.to_vec()))
    }

    pub(super) fn construct_string(
        &mut self,
        target: Option<&Value>,
        args: &[Value],
    ) -> VmResult<Value> {
        let units = self.string_argument(args)?;
        if let Some(target) = target {
            let prototype = self.native_allocation_prototype(target, "String.prototype")?;
            let object = self.box_string(&units)?;
            let Value::Object(id) = object else {
                unreachable!()
            };
            self.install_native_prototype(id, Some(&prototype), "String.prototype")?;
            return Ok(object);
        }
        self.charge(1)?;
        let prototype = self.get_binding_property(
            &self.realm_intrinsic("String"),
            &PropertyKey::from("prototype"),
            true,
        )?;
        let object = self.box_string(&units)?;
        if is_object(&prototype) && prototype != self.realm_intrinsic("String.prototype") {
            let Value::Object(id) = object else {
                unreachable!()
            };
            self.write_binding_prototype(id, &prototype)?;
        }
        Ok(object)
    }

    pub(super) fn this_string_value(&mut self, receiver: &Value) -> VmResult<Value> {
        match receiver {
            Value::String(_) => self.copy_library_value(receiver),
            Value::Object(object) => {
                let length = self
                    .heap
                    .string_object_length(*object)?
                    .ok_or(Stop::TYPE_ERROR)?;
                self.charge_units(length as usize)?;
                Ok(Value::String(
                    self.heap.string_object_data(*object, length)?,
                ))
            }
            value if *value == self.realm_intrinsic("String.prototype") => Ok(Value::from("")),
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn primitive_string_own_property(
        units: &[u16],
        key: &PropertyKey,
    ) -> Option<OwnProperty> {
        let PropertyKey::String(key) = key else {
            return None;
        };
        let length = units.len() as u32;
        if is_key(key, "length") {
            return Some(string_length_descriptor(length));
        }
        string_index(key, length).map(|index| string_index_descriptor(units[index as usize]))
    }
}
