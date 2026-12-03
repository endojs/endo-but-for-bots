//! Super references retain the selected base and raw or canonical key.

use crate::compiler::UpdateMode;

use super::{invalid_code, realm::PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn super_reference(&mut self, mode: u8) -> VmResult<()> {
        if mode > 1 {
            return Err(invalid_code("unknown super reference mode"));
        }
        let raw = self.pop()?;
        let home = self
            .frame
            .method_home
            .ok_or_else(|| invalid_code("super reference requires a method home"))?;
        self.charge(1)?;
        let base = self.binding_prototype(&Value::Object(home))?;
        self.push(base)?;
        self.push(raw)
    }

    pub(super) fn super_get(&mut self, mode: u8, canonical: bool) -> VmResult<()> {
        let raw = self.pop()?;
        let base = self.pop()?;
        let key = self.super_property_key(&base, raw, canonical)?;
        let receiver = self.super_receiver()?;
        self.charge(1)?;
        let value = self.get_binding_property_from(&base, &receiver, &key, true)?;
        match mode {
            0 => {}
            1 => self.push(receiver)?,
            2 => {
                if self.frame.derived.is_some() {
                    self.push(receiver)?;
                }
                self.push(base)?;
                self.push(key.into_value())?;
            }
            _ => return Err(invalid_code("unknown super get mode")),
        }
        self.push(value)
    }

    pub(super) fn super_finish(&mut self, mode: u8, canonical: bool) -> VmResult<()> {
        if mode == 2 {
            self.pop()?;
            self.pop()?;
            self.super_receiver()?;
            return Err(Stop::REFERENCE_ERROR);
        }
        if let Some(update) = UpdateMode::from_super_finish_mode(mode) {
            let old = self.pop()?;
            let raw = self.pop()?;
            let base = self.pop()?;
            let receiver = self.super_receiver()?;
            let key = self.super_property_key(&base, raw, true)?;
            let (next, result) = self.update_values(update, &old)?;
            self.charge(1)?;
            self.set_binding_property_from(&base, &receiver, &key, &next)?;
            return self.push(result);
        }
        let (value, prior) = match mode {
            0 | 1 => (Some(self.pop()?), None),
            3 => (None, None),
            4 => (Some(self.pop()?), Some(self.pop()?)),
            _ => return Err(invalid_code("unknown super finish mode")),
        };
        let raw = self.pop()?;
        let base = self.pop()?;
        let receiver = self.super_receiver()?;
        let value = match value {
            Some(value) => value,
            None => self.pop()?,
        };
        if mode == 1 {
            return self.push(value);
        }
        let key = self.super_property_key(&base, raw, canonical || mode == 4)?;
        self.charge(1)?;
        self.set_binding_property_from(&base, &receiver, &key, &value)?;
        if mode != 3 {
            self.push(prior.unwrap_or(value))?;
        }
        Ok(())
    }

    fn super_receiver(&mut self) -> VmResult<Value> {
        if self.frame.derived.is_some() {
            self.pop()
        } else {
            Ok(self.frame.receiver.clone())
        }
    }

    fn super_property_key(
        &mut self,
        base: &Value,
        key: Value,
        canonical: bool,
    ) -> VmResult<PropertyKey> {
        match base {
            Value::Null => return Err(Stop::TYPE_ERROR),
            Value::Object(_) | Value::Native(_) => {}
            _ => return Err(invalid_code("invalid super reference base")),
        }
        if canonical {
            PropertyKey::from_value(key)
        } else {
            self.binding_property_key(&key)
        }
    }
}
