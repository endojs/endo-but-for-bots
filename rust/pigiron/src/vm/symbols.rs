use crate::{
    heap::{
        symbol::{SymbolKind, SymbolMeta},
        DynamicSymbolId, ObjectKind, Value,
    },
    store::StoreGroup,
};

use super::{invalid_code, key_units, Stop, Vm, VmResult, MAX_STRING_UNITS};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn validate_dynamic_symbol(&mut self, id: DynamicSymbolId) -> VmResult<SymbolMeta> {
        self.charge(1)?;
        Ok(self.heap.symbol_meta(id)?)
    }

    fn symbol_text(&mut self, id: DynamicSymbolId, meta: SymbolMeta) -> VmResult<Option<Vec<u16>>> {
        if meta.kind == SymbolKind::FreshAbsent {
            return Ok(None);
        }
        let width = usize::try_from(meta.code_units).unwrap_or(usize::MAX);
        if width > MAX_STRING_UNITS {
            return Err(invalid_code("invalid Symbol description width"));
        }
        self.charge(1)?;
        self.charge_units(width)?;
        Ok(self.heap.symbol_text(id, meta)?)
    }

    fn symbol_spelling(&mut self, input: &Value) -> VmResult<Vec<u16>> {
        let value = self.primitive(input, true)?;
        let spelling = self.string(&value)?;
        if spelling.len() > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        Ok(spelling)
    }

    fn symbol_lookup(&mut self, spelling: &[u16]) -> VmResult<Option<DynamicSymbolId>> {
        self.charge_units(spelling.len())?;
        self.charge(1)?;
        Ok(self.heap.symbol_lookup(spelling)?)
    }

    pub(super) fn symbol_create(&mut self, input: &Value, registered: bool) -> VmResult<Value> {
        let spelling = if !registered && matches!(input, Value::Undefined) {
            None
        } else {
            Some(self.symbol_spelling(input)?)
        };
        if let Some(spelling) = spelling.as_deref().filter(|_| registered) {
            if let Some(id) = self.symbol_lookup(spelling)? {
                let meta = self.validate_dynamic_symbol(id)?;
                if meta.kind != SymbolKind::Registered {
                    return Err(invalid_code("Symbol registry points to fresh Symbol"));
                }
                let reverse = self.symbol_text(id, meta)?;
                self.charge_units(spelling.len())?;
                if reverse.as_deref() != Some(spelling) {
                    return Err(invalid_code("inconsistent Symbol registry spelling"));
                }
                return Ok(Value::DynamicSymbol(id));
            }
        }
        self.charge(1)?;
        let id = self
            .heap
            .symbol_next_id()?
            .ok_or(Stop::Resource("symbol-identities"))?;
        self.charge(1)?;
        self.heap.check_symbol_meta_absent(id)?;
        self.charge(1)?;
        self.heap.check_symbol_text_absent(id)?;
        self.charge(2 + u64::from(spelling.is_some()) + u64::from(registered))?;
        if let Some(spelling) = &spelling {
            self.charge_units(spelling.len())?;
            if registered {
                self.charge_units(spelling.len())?;
            }
        }
        self.heap
            .publish_symbol(id, spelling.as_deref(), registered)?;
        Ok(Value::DynamicSymbol(id))
    }

    pub(super) fn symbol_key_for(&mut self, input: &Value) -> VmResult<Value> {
        let id = match input {
            Value::Symbol(_) => return Ok(Value::Undefined),
            Value::DynamicSymbol(id) => *id,
            _ => return Err(Stop::TYPE_ERROR),
        };
        let meta = self.validate_dynamic_symbol(id)?;
        if meta.kind != SymbolKind::Registered {
            return Ok(Value::Undefined);
        }
        let spelling = self
            .symbol_text(id, meta)?
            .ok_or_else(|| invalid_code("registered Symbol lacks a spelling"))?;
        if self.symbol_lookup(&spelling)? != Some(id) {
            return Err(invalid_code("inconsistent Symbol registry identity"));
        }
        self.charge_units(spelling.len())?;
        Ok(Value::String(spelling))
    }

    pub(super) fn charge_symbol_box(&mut self, value: &Value) -> VmResult<()> {
        self.charge(1)?;
        if let Value::DynamicSymbol(id) = value {
            self.validate_dynamic_symbol(*id)?;
        }
        self.charge(1)
    }

    pub(super) fn box_symbol(&mut self, value: &Value) -> VmResult<Value> {
        self.charge_symbol_box(value)?;
        Ok(Value::Object(
            self.heap.allocate_symbol_wrapper(value.clone())?,
        ))
    }

    fn symbol_receiver(&mut self, receiver: &Value) -> VmResult<Value> {
        match receiver {
            Value::Symbol(_) | Value::DynamicSymbol(_) => Ok(receiver.clone()),
            Value::Object(id) if self.checked_kind(*id)? == ObjectKind::SymbolWrapper => {
                self.charge(1)?;
                Ok(self.heap.symbol_wrapper_slot(*id)?)
            }
            _ => Err(Stop::TYPE_ERROR),
        }
    }

    pub(super) fn symbol_value_of(&mut self, receiver: &Value) -> VmResult<Value> {
        let value = self.symbol_receiver(receiver)?;
        if let Value::DynamicSymbol(id) = value {
            self.validate_dynamic_symbol(id)?;
        }
        Ok(value)
    }

    pub(super) fn dynamic_symbol_description(
        &mut self,
        id: DynamicSymbolId,
    ) -> VmResult<Option<Vec<u16>>> {
        let meta = self.validate_dynamic_symbol(id)?;
        self.symbol_text(id, meta)
    }

    fn symbol_description_text(&mut self, receiver: &Value) -> VmResult<Option<Vec<u16>>> {
        match self.symbol_receiver(receiver)? {
            Value::Symbol(id) => Ok(Some(key_units(&format!("Symbol.{}", id.name())))),
            Value::DynamicSymbol(id) => self.dynamic_symbol_description(id),
            _ => Err(invalid_code("invalid SymbolData slot")),
        }
    }

    pub(super) fn symbol_description(&mut self, receiver: &Value) -> VmResult<Value> {
        let Some(text) = self.symbol_description_text(receiver)? else {
            return Ok(Value::Undefined);
        };
        self.charge_units(text.len())?;
        Ok(Value::String(text))
    }

    pub(super) fn symbol_descriptive_string(&mut self, receiver: &Value) -> VmResult<Value> {
        let text = self.symbol_description_text(receiver)?.unwrap_or_default();
        let width = "Symbol()".len() + text.len();
        if width > MAX_STRING_UNITS {
            return Err(Stop::Resource("string-code-units"));
        }
        self.charge_units(width)?;
        let mut result = Vec::with_capacity(width);
        result.extend("Symbol(".encode_utf16());
        result.extend(text);
        result.push(u16::from(b')'));
        Ok(Value::String(result))
    }
}
