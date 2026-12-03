//! Private binding references, iterator intervals and the formal cursor.

use crate::compiler::{BindingMode, Op, PatternAssignmentReference};

use super::{
    invalid_code, iterators::IteratorRecord, key_units, lexical_key, realm::PropertyKey,
    scoped_key, Change, ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult,
};

pub(super) struct LivePattern {
    pub(super) acquire: usize,
    pub(super) scope_depth: usize,
    pub(super) operand_depth: usize,
    pub(super) completion_depth: usize,
    pub(super) reference_depth: usize,
    pub(super) iterator: IteratorRecord,
}

pub(super) struct LiveReference {
    pub(super) compound: bool,
    pub(super) resolve: usize,
    pub(super) base: BindingBase,
}

#[derive(Clone, Copy)]
pub(super) enum BindingBase {
    Scope(ObjectId),
    ScriptLexical,
    Global,
    Unresolvable,
}

pub(super) struct FormalArguments {
    pub(super) values: Vec<Value>,
    pub(super) cursor: usize,
}

fn converted_key(value: Value) -> VmResult<PropertyKey> {
    match value {
        Value::String(key) => Ok(PropertyKey::String(key)),
        Value::Symbol(key) => Ok(PropertyKey::Symbol(key)),
        Value::DynamicSymbol(key) => Ok(PropertyKey::DynamicSymbol(key)),
        _ => Err(invalid_code("unconverted binding pattern key")),
    }
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(super) fn read_compound_name(&mut self, name: &str) -> VmResult<(BindingBase, Value)> {
        if let Some((base, _, cell)) = self.find_binding_base(name)? {
            let base = match base {
                BindingBase::ScriptLexical => BindingBase::Global,
                _ => base,
            };
            return Ok((base, cell.value.ok_or(Stop::REFERENCE_ERROR)?));
        }
        let receiver = Value::Object(self.frame.global);
        let key = key_units(name);
        if !self.has_binding_property(&receiver, &key)? {
            return Err(Stop::REFERENCE_ERROR);
        }
        Ok((BindingBase::Global, self.get_property(&receiver, &key)?))
    }

    pub(super) fn write_compound_name(
        &mut self,
        base: BindingBase,
        name: &str,
        value: &Value,
    ) -> VmResult<()> {
        let (key, mut cell) = match base {
            BindingBase::Scope(scope) => {
                let key = scoped_key(scope, name);
                let cell = self
                    .read_cell(key.clone())?
                    .ok_or_else(|| invalid_code("missing resolved compound assignment cell"))?;
                (key, cell)
            }
            BindingBase::Global => {
                let key = lexical_key(self.frame.compartment, name);
                if let Some(cell) = self.read_cell(key.clone())? {
                    (key, cell)
                } else {
                    let receiver = Value::Object(self.frame.global);
                    let key = key_units(name);
                    if !self.has_binding_property(&receiver, &key)? {
                        return Err(Stop::REFERENCE_ERROR);
                    }
                    return self.set_property(&receiver, &key, value);
                }
            }
            _ => return Err(invalid_code("invalid compound assignment reference base")),
        };
        cell.assign(value.clone(), false)?;
        self.meter_cell_write(&key, &cell)?;
        self.heap
            .group()
            .stage(&[Change::Put(key, cell.encode())], &[])?;
        Ok(())
    }

    pub(super) fn pattern_acquire(&mut self, acquire: usize) -> VmResult<()> {
        let source = self.pop()?;
        let iterator = self.get_iterator(&source)?;
        self.frame.patterns.push(LivePattern {
            acquire,
            scope_depth: self.frame.scopes.len(),
            operand_depth: self.frame.operands.len(),
            completion_depth: self.frame.saved_completions.len(),
            reference_depth: self.frame.references.len(),
            iterator,
        });
        Ok(())
    }

    pub(super) fn pattern_step(&mut self, read_value: bool) -> VmResult<Option<Value>> {
        let mut pattern = self.pop_pattern()?;
        let step = self.iterator_step(&mut pattern.iterator, read_value);
        if pattern.iterator.done {
            pattern.iterator.iterator = Value::Undefined;
            pattern.iterator.next = Value::Undefined;
        }
        self.frame.patterns.push(pattern);
        step
    }

    pub(super) fn pattern_array_rest(&mut self) -> VmResult<Value> {
        self.charge(1)?;
        let array = self.heap.allocate_array(0)?;
        let mut index = 0;
        while let Some(value) = self.pattern_step(true)? {
            self.define_rest_element(array, index, &value)?;
            index += 1;
        }
        Ok(Value::Object(array))
    }

    pub(super) fn pop_pattern(&mut self) -> VmResult<LivePattern> {
        self.frame
            .patterns
            .pop()
            .ok_or_else(|| invalid_code("missing live binding pattern"))
    }

    pub(super) fn pattern_key(&mut self) -> VmResult<Value> {
        let key = self.pop()?;
        Ok(match self.binding_property_key(&key)? {
            PropertyKey::String(key) => Value::String(key),
            PropertyKey::Symbol(key) => Value::Symbol(key),
            PropertyKey::DynamicSymbol(key) => Value::DynamicSymbol(key),
        })
    }

    pub(super) fn with_pattern_assignment_reference(
        &mut self,
        reference: PatternAssignmentReference,
        extract: impl FnOnce(&mut Self) -> VmResult<Value>,
    ) -> VmResult<Value> {
        let width = reference.width(self.frame.derived.is_some());
        let mut held = [None, None, None];
        for operand in held[..width].iter_mut().rev() {
            *operand = Some(self.pop()?);
        }
        let value = extract(self)?;
        for operand in held.into_iter().flatten() {
            self.push(operand)?;
        }
        Ok(value)
    }

    pub(super) fn pattern_get(&mut self, count: u32, retain: bool) -> VmResult<Value> {
        let key = converted_key(self.pop()?)?;
        let source_index = self
            .frame
            .operands
            .len()
            .checked_sub(count as usize + 1)
            .ok_or_else(|| invalid_code("missing binding pattern source"))?;
        // A getter may reenter the VM with a different frame.
        let source = self.frame.operands[source_index].clone();
        let value = self.iterator_get(&source, &key)?;
        if retain {
            self.push(match key {
                PropertyKey::String(key) => Value::String(key),
                PropertyKey::Symbol(key) => Value::Symbol(key),
                PropertyKey::DynamicSymbol(key) => Value::DynamicSymbol(key),
            })?;
        }
        Ok(value)
    }

    pub(super) fn pattern_object_rest(&mut self, count: u32) -> VmResult<Value> {
        let excluded = self
            .take(count as usize)?
            .into_iter()
            .map(converted_key)
            .collect::<VmResult<Vec<_>>>()?;
        let source = self.pop()?;
        self.charge(1)?;
        let result = self.heap.allocate(ObjectKind::Ordinary)?;
        if self.profile.has_object_rest_spread() {
            self.copy_data_properties(result, &source, &excluded)?;
            return Ok(Value::Object(result));
        }
        let source = match source {
            Value::String(units) => self.box_string(&units)?,
            // Other primitives have no own properties in their wrappers.
            Value::Object(_) | Value::Native(_) => source,
            _ => return Ok(Value::Object(result)),
        };
        let keys = self.binding_key_snapshot(&source, false)?;
        'candidate: for key in keys {
            for excluded in &excluded {
                self.charge(1)?;
                if let (PropertyKey::String(key), PropertyKey::String(excluded)) = (&key, excluded)
                {
                    self.charge_units(key.len())?;
                    self.charge_units(excluded.len())?;
                }
                if &key == excluded {
                    continue 'candidate;
                }
            }
            self.charge(1)?;
            if !self
                .binding_own_property(&source, &key)?
                .is_some_and(|descriptor| descriptor.enumerable())
            {
                continue;
            }
            let value = self.iterator_get(&source, &key)?;
            self.charge(1)?;
            let defined = match key {
                PropertyKey::String(key) => self
                    .heap
                    .define_data_property(result, &key, &value, true, true, true)?,
                _ => self.heap.define_symbol_data_property(
                    result,
                    key.symbol_key().unwrap(),
                    &value,
                    true,
                    true,
                    true,
                )?,
            };
            if !defined {
                return Err(invalid_code("object rest rejected an own data property"));
            }
        }
        Ok(Value::Object(result))
    }

    pub(super) fn pattern_resolve(
        &mut self,
        resolve: usize,
        mode: BindingMode,
        name: &str,
    ) -> VmResult<()> {
        let base = if mode == BindingMode::Initialize {
            match self.frame.scopes.last() {
                Some(Some(scope)) => BindingBase::Scope(*scope),
                Some(None) => return Err(invalid_code("initialization in an empty block")),
                None => BindingBase::ScriptLexical,
            }
        } else if let Some((base, _, _)) = self.find_binding_base(name)? {
            base
        } else {
            let receiver = Value::Object(self.frame.global);
            if self.has_binding_property(&receiver, &key_units(name))? {
                BindingBase::Global
            } else {
                BindingBase::Unresolvable
            }
        };
        self.frame.references.push(LiveReference {
            compound: false,
            resolve,
            base,
        });
        Ok(())
    }

    pub(super) fn pattern_bind(&mut self, ops: &[Op]) -> VmResult<()> {
        let value = self.pop()?;
        let reference = self
            .frame
            .references
            .pop()
            .filter(|reference| !reference.compound)
            .ok_or_else(|| invalid_code("missing resolved pattern binding"))?;
        let Some(Op::PatternResolve(mode, name)) = ops.get(reference.resolve) else {
            return Err(invalid_code("invalid binding reference origin"));
        };
        let (key, cell) = match reference.base {
            BindingBase::Scope(scope) => (scoped_key(scope, name), None),
            BindingBase::ScriptLexical => (lexical_key(self.frame.compartment, name), None),
            BindingBase::Global => {
                let receiver = Value::Object(self.frame.global);
                if self.profile.supports_assignment_patterns() {
                    // A selected Global Environment delegates to its current
                    // declarative record before its strict Object Environment.
                    let lexical = lexical_key(self.frame.compartment, name);
                    if let Some(cell) = self.read_cell(lexical.clone())? {
                        (lexical, Some(cell))
                    } else {
                        let key = key_units(name);
                        if !self.has_binding_property(&receiver, &key)? {
                            return Err(Stop::REFERENCE_ERROR);
                        }
                        return self.set_property(&receiver, &key, &value);
                    }
                } else {
                    return self.set_property(&receiver, &key_units(name), &value);
                }
            }
            BindingBase::Unresolvable => return Err(Stop::REFERENCE_ERROR),
        };
        let mut cell = match cell {
            Some(cell) => cell,
            None => self
                .read_cell(key.clone())?
                .ok_or_else(|| invalid_code("missing resolved pattern cell"))?,
        };
        cell.assign(value, *mode == BindingMode::Initialize)?;
        self.heap
            .group()
            .stage(&[Change::Put(key, cell.encode())], &[])?;
        Ok(())
    }

    pub(super) fn formal_value(&mut self) -> VmResult<Value> {
        let args = self
            .frame
            .formal_arguments
            .as_mut()
            .ok_or_else(|| invalid_code("missing formal argument cursor"))?;
        let value = args
            .values
            .get(args.cursor)
            .cloned()
            .unwrap_or(Value::Undefined);
        args.cursor += 1;
        Ok(value)
    }

    pub(super) fn formal_rest(&mut self) -> VmResult<Value> {
        let args = self
            .frame
            .formal_arguments
            .as_mut()
            .ok_or_else(|| invalid_code("missing formal argument cursor"))?;
        let remaining = std::mem::take(&mut args.values)
            .into_iter()
            .skip(args.cursor);
        self.charge(1)?;
        let length = u32::try_from(remaining.len()).map_err(|_| Stop::Resource("array-length"))?;
        let array = self.heap.allocate_array(length)?;
        for (index, value) in remaining.enumerate() {
            self.define_rest_element(array, index as u32, &value)?;
        }
        Ok(Value::Object(array))
    }

    fn define_rest_element(&mut self, array: ObjectId, index: u32, value: &Value) -> VmResult<()> {
        if index == u32::MAX {
            return Err(Stop::Resource("array-length"));
        }
        self.charge(1)?;
        let key = key_units(&index.to_string());
        if !self
            .heap
            .define_data_property(array, &key, value, true, true, true)?
        {
            return Err(invalid_code("array rest rejected an own data property"));
        }
        Ok(())
    }
}
