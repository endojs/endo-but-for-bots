//! Profile 5 declaration instantiation and update references.

use crate::{
    compiler::{Binding, UpdateMode},
    heap::{ObjectKind, Value},
    store::{Change, PointKey, StoreGroup},
};

use super::{
    bigint::{BigIntOperand, Numeric},
    closures::global_function_key,
    invalid_code, key_units, lexical_key, read_point, scoped_key, Cell, Stop, Vm, VmResult,
};

impl<G: StoreGroup> Vm<'_, G> {
    fn check_global_declarations(
        &mut self,
        bindings: &[Binding],
        functions: &[(String, u32)],
        vars: &[String],
    ) -> VmResult<()> {
        let compartment = self.frame.compartment;
        let global = self.frame.global;
        for binding in bindings {
            self.charge(1)?;
            let name = &binding.name;
            let declared =
                read_point(self.heap.group(), global_function_key(compartment, name), 1)?;
            if declared.as_deref().is_some_and(|record| record != [1]) {
                return Err(invalid_code("invalid global declared-name marker"));
            }
            if declared.is_some()
                || self.read_cell(lexical_key(compartment, name))?.is_some()
                || self
                    .heap
                    .own_property(global, &key_units(name))?
                    .is_some_and(|descriptor| !descriptor.configurable())
            {
                return Err(Stop::SYNTAX_ERROR);
            }
        }
        for name in functions.iter().map(|(name, _)| name).chain(vars) {
            self.charge(1)?;
            if self.read_cell(lexical_key(compartment, name))?.is_some() {
                return Err(Stop::SYNTAX_ERROR);
            }
        }
        for (name, _) in functions {
            self.charge(1)?;
            let allowed = match self.heap.own_property(global, &key_units(name))? {
                None => self.heap.is_extensible(global)?,
                Some(descriptor) => {
                    descriptor.configurable() || descriptor.writable() && descriptor.enumerable()
                }
            };
            if !allowed {
                return Err(Stop::TYPE_ERROR);
            }
        }
        for name in vars {
            self.charge(1)?;
            if self.heap.own_property(global, &key_units(name))?.is_none()
                && !self.heap.is_extensible(global)?
            {
                return Err(Stop::TYPE_ERROR);
            }
        }
        Ok(())
    }

    pub(super) fn instantiate_body(
        &mut self,
        script: bool,
        separate_vars: bool,
        bindings: &[Binding],
        functions: &[(String, u32)],
        vars: &[String],
    ) -> VmResult<()> {
        let compartment = self.frame.compartment;
        let global = self.frame.global;
        if script {
            self.check_global_declarations(bindings, functions, vars)?;
        }
        let parameters = if script {
            None
        } else {
            Some(
                self.frame
                    .scopes
                    .last()
                    .copied()
                    .flatten()
                    .ok_or_else(|| invalid_code("missing parameter environment"))?,
            )
        };
        let variable = if separate_vars {
            self.charge(1)?;
            let scope = self.heap.allocate(ObjectKind::Ordinary)?;
            self.frame.scopes.push(Some(scope));
            Some(scope)
        } else {
            parameters
        };

        if let Some(variable) = variable {
            let selected = functions.iter().map(|(name, _)| (name, false));
            let vars = vars.iter().map(|name| (name, true));
            for (name, copy_parameter) in selected.chain(vars) {
                self.charge(1)?;
                let key = scoped_key(variable, name);
                if self.read_cell(key.clone())?.is_none() {
                    let initial = if separate_vars && copy_parameter {
                        self.charge(1)?;
                        let parameters =
                            parameters.expect("separate variable environment in a function");
                        self.read_cell(scoped_key(parameters, name))?
                            .map(|cell| {
                                cell.value.ok_or_else(|| {
                                    invalid_code("uninitialized parameter after prologue")
                                })
                            })
                            .transpose()?
                            .unwrap_or(Value::Undefined)
                    } else {
                        Value::Undefined
                    };
                    self.add_cell(key, true, Some(initial))?;
                }
            }
        }

        let lexical = if !script && !bindings.is_empty() {
            self.charge(1)?;
            Some(self.heap.allocate(ObjectKind::Ordinary)?)
        } else {
            None
        };
        if !script {
            self.frame.scopes.push(lexical);
        }
        for binding in bindings {
            self.charge(1)?;
            let key = match lexical {
                Some(scope) => scoped_key(scope, &binding.name),
                None => lexical_key(compartment, &binding.name),
            };
            self.add_cell(key, binding.mutable, None)?;
        }
        for (name, function) in functions {
            self.charge(1)?;
            let value = self.make_function(*function)?;
            if let Some(variable) = variable {
                self.assign_resolved_cell(scoped_key(variable, name), value)?;
            } else {
                // Both permitted cases produce these same attributes.
                if !self.heap.define_data_property(
                    global,
                    &key_units(name),
                    &value,
                    true,
                    true,
                    false,
                )? {
                    return Err(invalid_code("global function changed after preflight"));
                }
                self.record_global_declaration(name)?;
            }
        }
        if script {
            for name in vars {
                self.charge(1)?;
                let key = key_units(name);
                if self.heap.own_property(global, &key)?.is_none()
                    && !self.heap.define_data_property(
                        global,
                        &key,
                        &Value::Undefined,
                        true,
                        true,
                        false,
                    )?
                {
                    return Err(invalid_code("global var changed after preflight"));
                }
                self.record_global_declaration(name)?;
            }
        }
        Ok(())
    }

    pub(super) fn add_cell(
        &mut self,
        key: PointKey,
        mutable: bool,
        value: Option<Value>,
    ) -> VmResult<()> {
        self.charge(1)?;
        let cell = Cell { mutable, value };
        self.meter_cell_write(&key, &cell)?;
        self.heap
            .group()
            .stage(&[Change::Put(key, cell.encode())], &[])?;
        Ok(())
    }

    fn record_global_declaration(&mut self, name: &str) -> VmResult<()> {
        self.heap.group().stage(
            &[Change::Put(
                global_function_key(self.frame.compartment, name),
                vec![1],
            )],
            &[],
        )?;
        Ok(())
    }

    fn assign_resolved_cell(&mut self, key: PointKey, value: Value) -> VmResult<()> {
        let mut cell = self
            .read_cell(key.clone())?
            .ok_or_else(|| invalid_code("missing resolved binding"))?;
        cell.assign(value, false)?;
        self.meter_cell_write(&key, &cell)?;
        self.heap
            .group()
            .stage(&[Change::Put(key, cell.encode())], &[])?;
        Ok(())
    }

    pub(super) fn update_values(
        &mut self,
        mode: UpdateMode,
        value: &Value,
    ) -> VmResult<(Value, Value)> {
        let increment = matches!(
            mode,
            UpdateMode::PrefixIncrement | UpdateMode::PostfixIncrement
        );
        let old = if self.profile.supports_bigint_arithmetic() {
            self.numeric_value(value)?
        } else {
            Numeric::Number(self.numeric_number(value, false)?)
        };
        let (old, next) = match old {
            Numeric::Number(old) => {
                let next = if increment { old + 1.0 } else { old - 1.0 };
                (Value::Number(old), Value::Number(next))
            }
            Numeric::BigInt(old) => {
                let next = self.bigint_arithmetic(&old, BigIntOperand::Unit { increment })?;
                (Value::BigInt(old), next)
            }
        };
        let result = match mode {
            UpdateMode::PrefixIncrement | UpdateMode::PrefixDecrement => next.clone(),
            UpdateMode::PostfixIncrement | UpdateMode::PostfixDecrement => old,
        };
        Ok((next, result))
    }

    pub(super) fn update_name(&mut self, mode: UpdateMode, name: &str) -> VmResult<Value> {
        self.charge(1)?;
        if self.profile.supports_bigint_arithmetic() {
            let (base, value) = self.read_compound_name(name)?;
            let (next, result) = self.update_values(mode, &value)?;
            self.charge(1)?;
            self.write_compound_name(base, name, &next)?;
            return Ok(result);
        }
        if let Some((key, cell)) = self.find_binding(name)? {
            let value = cell.value.ok_or(Stop::REFERENCE_ERROR)?;
            let (next, result) = self.update_values(mode, &value)?;
            self.charge(1)?;
            self.assign_resolved_cell(key, next)?;
            return Ok(result);
        }

        let key = key_units(name);
        let receiver = Value::Object(self.frame.global);
        if !self.has_binding_property(&receiver, &key)? {
            return Err(Stop::REFERENCE_ERROR);
        }
        let value = self.get_property(&receiver, &key)?;
        let (next, result) = self.update_values(mode, &value)?;
        self.charge(1)?;
        self.set_property(&receiver, &key, &next)?;
        Ok(result)
    }

    pub(super) fn update_member(
        &mut self,
        mode: UpdateMode,
        receiver: &Value,
        key: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        if matches!(receiver, Value::Undefined | Value::Null) {
            return Err(Stop::TYPE_ERROR);
        }
        let key = self.binding_property_key(key)?;
        let value = self.get_binding_property(receiver, &key, false)?;
        let (next, result) = self.update_values(mode, &value)?;
        self.charge(1)?;
        self.set_binding_property(receiver, &key, &next)?;
        Ok(result)
    }
}
