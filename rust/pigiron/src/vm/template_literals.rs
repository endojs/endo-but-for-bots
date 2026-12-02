//! Execute verified template instructions using ordinary heap values.

use crate::compiler::{AwaitSite, TemplateSegment};
use crate::heap::template_literals::site_key;

use super::{
    invalid_code, key_units, Change, ObjectId, ObjectKind, ScriptProgram, Stop, StoreGroup, Value,
    Vm, VmResult, MAX_STRING_UNITS, STACK_LIMIT,
};

pub(super) fn check_string_operands(site: &AwaitSite, operands: &[Value]) -> VmResult<()> {
    for &position in &site.string_operands {
        if !matches!(operands.get(position), Some(Value::String(_))) {
            return Err(invalid_code("invalid retained template String operand"));
        }
    }
    Ok(())
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn template_concat(&mut self, segments: u32) -> VmResult<Value> {
        let count = (segments as usize) * 2 - 1;
        let start = self
            .frame
            .operands
            .len()
            .checked_sub(count)
            .ok_or_else(|| invalid_code("template operand underflow"))?;
        let mut total = 0;
        for part in &self.frame.operands[start..] {
            let Value::String(units) = part else {
                return Err(invalid_code("non-String template operand"));
            };
            total += units.len();
            if total > MAX_STRING_UNITS {
                return Err(Stop::Resource("string-code-units"));
            }
        }
        self.charge(1 + count as u64 + (total as u64).div_ceil(64))?;
        let mut result = Vec::with_capacity(total);
        for part in self.frame.operands.drain(start..) {
            let Value::String(units) = part else {
                return Err(invalid_code("non-String template operand"));
            };
            result.extend_from_slice(&units);
        }
        Ok(Value::String(result))
    }

    pub(super) fn template_object(
        &mut self,
        program: &ScriptProgram,
        function: usize,
        op_index: usize,
        segments: &[TemplateSegment],
    ) -> VmResult<Value> {
        if self.frame.operands.len() == STACK_LIMIT {
            return Err(Stop::Resource("operands"));
        }
        let artifact = program
            .identity()
            .ok_or_else(|| invalid_code("template instruction has no artifact identity"))?;
        let function =
            u32::try_from(function).map_err(|_| invalid_code("invalid template function index"))?;
        let offset = program
            .template_site_offset(function, op_index)
            .ok_or_else(|| invalid_code("invalid template instruction address"))?;
        let key = site_key(&artifact, function, offset);
        self.charge(1)?;
        if let Some(record) = self.heap.group().read_bounded(&key, 8)? {
            let cooked = ObjectId::read(&record)?;
            self.charge(1)?;
            if self.heap.kind(cooked)? != ObjectKind::Array {
                return Err(invalid_code("template site does not reference an Array"));
            }
            return Ok(Value::Object(cooked));
        }

        let length = segments.len() as u32;
        self.charge(1)?;
        let cooked = self.heap.allocate_array(length)?;
        self.charge(1)?;
        let raw = self.heap.allocate_array(length)?;
        for (index, (cooked_units, raw_units)) in segments.iter().enumerate() {
            let name = key_units(&index.to_string());
            let cooked_len = cooked_units.as_ref().map_or(0, Vec::len);
            self.charge(1 + (cooked_len as u64).div_ceil(64))?;
            let value = cooked_units
                .as_ref()
                .map_or(Value::Undefined, |units| Value::String(units.clone()));
            self.heap
                .write_template_property(cooked, &name, &value, true)?;

            self.charge(1 + (raw_units.len() as u64).div_ceil(64))?;
            self.heap.write_template_property(
                raw,
                &name,
                &Value::String(raw_units.clone()),
                true,
            )?;
        }
        self.charge(1)?;
        self.heap.freeze_template_array(raw)?;
        self.charge(1)?;
        self.heap
            .write_template_property(cooked, &key_units("raw"), &Value::Object(raw), false)?;
        self.charge(1)?;
        self.heap.freeze_template_array(cooked)?;
        self.charge(1)?;
        self.heap
            .group()
            .stage(&[Change::Put(key, cooked.to_bytes().to_vec())], &[])?;
        Ok(Value::Object(cooked))
    }
}
