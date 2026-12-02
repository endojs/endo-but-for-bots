//! Private literal targets and profile 15 CopyDataProperties.

use crate::{compiler::ActiveObjectLiteral, realm_manifest::SymbolId};

use super::{
    invalid_code, realm::PropertyKey, ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn object_literal_begin(
        &mut self,
        begin: usize,
        byte_offset: u32,
        end: usize,
    ) -> VmResult<()> {
        if self.frame.object_literals.len()
            + self.frame.spreads.len()
            + self.frame.loops.len()
            + self.frame.patterns.len()
            + self.frame.protected.active.len()
            >= 256
        {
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
        let keys = self.copy_key_snapshot(source)?;
        'candidate: for key in keys {
            for omitted in excluded {
                self.charge(1)?;
                if let (PropertyKey::String(candidate), PropertyKey::String(omitted)) =
                    (&key, omitted)
                {
                    self.charge_units(candidate.len())?;
                    self.charge_units(omitted.len())?;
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
            let key = match &key {
                PropertyKey::String(units) => CopyKey::String(units),
                PropertyKey::Symbol(symbol) => CopyKey::Symbol(*symbol),
            };
            self.define_copy_property(target, key, &value)?;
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
        let defined = match key {
            CopyKey::String(units) => self
                .heap
                .define_data_property(target, units, value, true, true, true)?,
            CopyKey::Symbol(symbol) => self
                .heap
                .define_symbol_data_property(target, symbol, value, true, true, true)?,
        };
        if !defined {
            return Err(invalid_code("private object rejected an own data property"));
        }
        Ok(())
    }
}

enum CopyKey<'a> {
    String(&'a [u16]),
    Symbol(SymbolId),
}
