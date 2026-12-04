//! Private literal targets and profile 15 CopyDataProperties.

use crate::{
    compiler::{ActiveObjectLiteral, MethodKind},
    heap::OwnProperty,
    heap::SymbolKey,
};

use super::{
    invalid_code, realm::PropertyKey, ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

pub(super) enum AccessorKey<'a> {
    Literal(&'a [u16]),
    Computed(&'a PropertyKey),
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn object_literal_begin(
        &mut self,
        begin: usize,
        byte_offset: u32,
        end: usize,
    ) -> VmResult<()> {
        if self.private_region_count() >= 256 {
            return Err(Stop::Resource("private-regions"));
        }
        let operand = self.frame.operands.len();
        self.charge(1)?;
        let target = self.heap.allocate(ObjectKind::Ordinary)?;
        self.push(Value::Object(target))?;
        self.frame.object_literals.push(ActiveObjectLiteral {
            begin,
            end,
            byte_offset,
            operand,
        });
        Ok(())
    }

    fn object_literal_target(&self, remaining: usize) -> VmResult<ObjectId> {
        let literal = self
            .frame
            .object_literals
            .last()
            .ok_or_else(|| invalid_code("missing active object literal"))?;
        if literal.operand + 1 + remaining != self.frame.operands.len() {
            return Err(invalid_code("invalid active object literal layout"));
        }
        let Value::Object(target) = self.frame.operands[literal.operand] else {
            return Err(invalid_code("invalid active object literal target"));
        };
        Ok(target)
    }

    pub(super) fn object_literal_define(&mut self, key: &[u16]) -> VmResult<()> {
        let target = self.object_literal_target(1)?;
        let value = self.pop()?;
        self.define_copy_property(target, CopyKey::String(key), &value)
    }

    pub(super) fn object_literal_key(&mut self) -> VmResult<()> {
        self.object_literal_target(1)?;
        let raw = self.pop()?;
        let key = self.binding_property_key(&raw)?;
        self.push(key.into_value())
    }

    pub(super) fn object_literal_define_computed(&mut self) -> VmResult<()> {
        let target = self.object_literal_target(2)?;
        let value = self.pop()?;
        let key = PropertyKey::from_value(self.pop()?)?;
        self.charge_computed_key(&key)?;
        self.define_copy_property(target, CopyKey::from(&key), &value)
    }

    pub(super) fn object_literal_pending_key(&self) -> VmResult<&Value> {
        self.object_literal_target(1)?;
        self.frame
            .operands
            .last()
            .ok_or_else(|| invalid_code("missing computed function name"))
    }

    pub(super) fn object_literal_make_named(&mut self, function: u32) -> VmResult<()> {
        let key = PropertyKey::from_value(self.object_literal_pending_key()?.clone())?;
        let (function, method) = self.make_literal_callable(function, Some(&key), None)?;
        if method.is_some() {
            return Err(invalid_code("computed anonymous entry is a method"));
        }
        self.push(function)
    }

    pub(super) fn object_literal_method(&mut self, function: u32) -> VmResult<()> {
        let target = self.object_literal_target(1)?;
        let key = PropertyKey::from_value(self.pop()?)?;
        let (method, kind) = self.make_literal_callable(function, Some(&key), Some(target))?;
        self.charge_computed_key(&key)?;
        match kind {
            Some(MethodKind::Ordinary) => {
                self.define_copy_property(target, CopyKey::from(&key), &method)
            }
            Some(kind @ (MethodKind::Getter | MethodKind::Setter)) => {
                if !self.define_literal_accessor(
                    target,
                    AccessorKey::Computed(&key),
                    method,
                    kind,
                    false,
                )? {
                    return Err(invalid_code("private object rejected an own accessor"));
                }
                Ok(())
            }
            None => Err(invalid_code("object method entry is not a method")),
        }
    }

    pub(super) fn define_literal_accessor(
        &mut self,
        target: ObjectId,
        key: AccessorKey<'_>,
        method: Value,
        kind: MethodKind,
        class_member: bool,
    ) -> VmResult<bool> {
        self.charge(1)?;
        let old = match key {
            AccessorKey::Literal(key) => self.heap.own_property(target, key)?,
            AccessorKey::Computed(key) => self.binding_own_property(&Value::Object(target), key)?,
        };
        let (get, set) = match (kind, old) {
            (MethodKind::Getter, Some(OwnProperty::Accessor { set, .. })) => (Some(method), set),
            (MethodKind::Setter, Some(OwnProperty::Accessor { get, .. })) => (get, Some(method)),
            (MethodKind::Getter, _) => (Some(method), None),
            (MethodKind::Setter, _) => (None, Some(method)),
            (MethodKind::Ordinary, _) => unreachable!("accessor definition"),
        };
        if class_member {
            self.charge(1)?;
        }
        let enumerable = !class_member;
        Ok(match key {
            AccessorKey::Literal(key) => self
                .heap
                .define_accessor(target, key, get, set, enumerable, true)?,
            AccessorKey::Computed(PropertyKey::String(key)) => self
                .heap
                .define_accessor(target, key, get, set, enumerable, true)?,
            AccessorKey::Computed(key) => self.heap.define_symbol_accessor(
                target,
                key.symbol_key().unwrap(),
                get,
                set,
                enumerable,
                true,
            )?,
        })
    }

    pub(super) fn charge_computed_key(&mut self, key: &PropertyKey) -> VmResult<()> {
        if let PropertyKey::String(units) = key {
            self.charge_units(units.len())?;
        }
        Ok(())
    }

    pub(super) fn object_literal_spread(&mut self) -> VmResult<()> {
        let target = self.object_literal_target(1)?;
        let source = self.pop()?;
        self.copy_data_properties(target, &source, &[])
    }

    pub(super) fn object_literal_set_prototype(&mut self) -> VmResult<()> {
        let target = self.object_literal_target(1)?;
        let prototype = self.pop()?;
        if matches!(prototype, Value::Null | Value::Object(_) | Value::Native(_)) {
            self.charge(1)?;
            self.write_binding_prototype(target, &prototype)?;
        }
        Ok(())
    }

    pub(super) fn object_literal_end(&mut self, end: usize) -> VmResult<()> {
        self.object_literal_target(0)?;
        if self
            .frame
            .object_literals
            .last()
            .is_none_or(|literal| literal.end != end)
        {
            return Err(invalid_code("incorrect object literal end"));
        }
        self.frame.object_literals.pop();
        Ok(())
    }

    pub(super) fn trim_private_regions_to(&mut self, destination: Option<usize>) -> VmResult<()> {
        self.retire_classes_to(destination)?;
        self.retire_spreads_to(destination)?;
        while self.frame.object_literals.last().is_some_and(|literal| {
            destination.is_none_or(|target| !(literal.begin < target && target <= literal.end))
        }) {
            self.frame.object_literals.pop();
        }
        Ok(())
    }

    pub(super) fn copy_data_properties(
        &mut self,
        target: ObjectId,
        source: &Value,
        excluded: &[PropertyKey],
    ) -> VmResult<()> {
        if matches!(source, Value::Null | Value::Undefined) {
            return Ok(());
        }

        // A primitive String's own virtual indices implement the boxed view.
        // Other primitives have no own candidate properties.
        let boxed = self.box_reflection_primitive(source)?;
        let source = boxed.as_ref().unwrap_or(source);
        if self.is_guest_proxy(source)? {
            return self.with_guest_own_keys(source, |vm, keys| {
                vm.copy_selected_properties(target, source, excluded, keys)
            });
        }
        let keys = self.copy_key_snapshot(source)?;
        self.copy_selected_properties(target, source, excluded, keys)
    }

    fn copy_selected_properties(
        &mut self,
        target: ObjectId,
        source: &Value,
        excluded: &[PropertyKey],
        keys: Vec<PropertyKey>,
    ) -> VmResult<()> {
        'candidate: for key in keys {
            for omitted in excluded {
                self.charge(1)?;
                if let (PropertyKey::String(candidate), PropertyKey::String(omitted)) =
                    (&key, omitted)
                {
                    self.charge_units(candidate.len())?;
                    self.charge_units(omitted.len())?;
                }
                self.validate_dynamic_key(&key)?;
                if &key != omitted {
                    self.validate_dynamic_key(omitted)?;
                }
                if &key == omitted {
                    continue 'candidate;
                }
            }

            self.charge(1)?;
            if !self.copy_own_enumerable(source, &key)? {
                continue;
            }
            self.charge(1)?;
            let value = self.get_binding_property(source, &key, true)?;
            self.define_copy_property(target, CopyKey::from(&key), &value)?;
        }
        Ok(())
    }

    fn define_copy_property(
        &mut self,
        target: ObjectId,
        key: CopyKey<'_>,
        value: &Value,
    ) -> VmResult<()> {
        self.charge(1)?;
        if let Value::String(units) = value {
            self.charge_units(units.len())?;
        }
        if let Value::BigInt(payload) = value {
            let key_width = match key {
                CopyKey::String(units) => 9 + 2 * units.len(),
                CopyKey::Symbol(symbol) => symbol.stored_width(),
            };
            self.charge((key_width + 2 * (1 + payload.len())) as u64)?;
        }
        let defined = match key {
            CopyKey::String(units) => self
                .heap
                .define_data_property(target, units, value, true, true, true)?,
            CopyKey::Symbol(symbol) => {
                if let SymbolKey::Dynamic(id) = symbol {
                    self.validate_dynamic_symbol(id)?;
                }
                self.heap
                    .define_symbol_data_property(target, symbol, value, true, true, true)?
            }
        };
        if !defined {
            return Err(invalid_code("private object rejected an own data property"));
        }
        Ok(())
    }
}

enum CopyKey<'a> {
    String(&'a [u16]),
    Symbol(SymbolKey),
}

impl<'a> From<&'a PropertyKey> for CopyKey<'a> {
    fn from(key: &'a PropertyKey) -> Self {
        match key {
            PropertyKey::String(units) => Self::String(units),
            _ => Self::Symbol(key.symbol_key().unwrap()),
        }
    }
}
