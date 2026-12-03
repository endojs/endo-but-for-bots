//! Guest compartment entry points for the Bindings Script profile.

use std::{mem, rc::Rc};

use crate::{
    compiler::{strict_binding_name, ScriptProfile, MAX_SOURCE_BYTES},
    heap::{Native, ObjectKind, OwnKey, Value},
    program_wire::{
        read_artifact_len, read_granted_code, resolve_grant, GrantedCode, ProgramError, WireError,
    },
    store::StoreGroup,
    syntax::{identifier_part, identifier_start},
};

use crate::vm::{
    invalid_code, promises::ActiveScript, Frame, Stop, Vm, VmResult, MAX_STRING_UNITS,
};

pub(in crate::vm) fn valid_compartment_binding_name(
    profile: ScriptProfile,
    name: &str,
    units: &[u16],
) -> bool {
    let mut chars = name.chars();
    units.len() <= MAX_STRING_UNITS
        && chars.next().is_some_and(identifier_start)
        && chars.all(identifier_part)
        && strict_binding_name(name, false)
        && !profile.manifest().is_protected(units)
}

impl<G: StoreGroup> Vm<'_, G> {
    pub(in crate::vm) fn construct_compartment(
        &mut self,
        callee: &Value,
        new_target: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let allocation_prototype = if self.distinct_native_target(callee, new_target) {
            Some(self.native_allocation_prototype(new_target, "Object.prototype")?)
        } else {
            None
        };
        let bag = match args {
            [] | [Value::Undefined] => {
                return self.create_guest_compartment(&[], allocation_prototype.as_ref())
            }
            [Value::Object(bag)]
                if matches!(
                    self.checked_kind(*bag)?,
                    ObjectKind::Ordinary | ObjectKind::Arguments
                ) =>
            {
                *bag
            }
            _ => return Err(Stop::TYPE_ERROR),
        };
        self.charge(1)?;
        if self.heap.compartment_receiver(bag)?.is_some() {
            return Err(Stop::TYPE_ERROR);
        }
        let prototype = self.binding_prototype(&Value::Object(bag))?;
        if prototype != Value::Null && prototype != self.realm_intrinsic("Object.prototype") {
            return Err(Stop::TYPE_ERROR);
        }

        let keys = self.binding_own_keys(bag)?;
        let mut endowments = Vec::with_capacity(keys.len());
        for key in keys {
            let OwnKey::String(key) = key else {
                return Err(Stop::TYPE_ERROR);
            };
            self.charge_units(key.len())?;
            let name = String::from_utf16(&key).map_err(|_| Stop::TYPE_ERROR)?;
            if !valid_compartment_binding_name(self.profile, &name, &key) {
                return Err(Stop::TYPE_ERROR);
            }
            let value = self
                .heap
                .own_property(bag, &key)?
                .ok_or_else(|| invalid_code("missing indexed endowment property"))?
                .into_data()
                .ok_or(Stop::TYPE_ERROR)?;
            match &value {
                Value::String(units) => self.charge_units(units.len())?,
                Value::Native(Native::ByteOut { identity, tag }) => {
                    self.endowment_home(*identity, *tag)?;
                }
                _ => {}
            }
            endowments.push((name, value));
        }
        self.create_guest_compartment(&endowments, allocation_prototype.as_ref())
    }

    fn require_compartment(&mut self, receiver: &Value) -> VmResult<crate::heap::GuestCompartment> {
        let Value::Object(object) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        self.heap
            .compartment_receiver(*object)?
            .ok_or(Stop::TYPE_ERROR)
    }

    pub(super) fn compartment_global_this(&mut self, receiver: &Value) -> VmResult<Value> {
        Ok(Value::Object(self.require_compartment(receiver)?.global))
    }

    pub(super) fn evaluate_compartment(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let target = self.require_compartment(receiver)?;
        let [Value::String(units)] = args else {
            return Err(Stop::TYPE_ERROR);
        };
        self.charge_units(units.len())?;
        // Admitted compiler inputs are UTF-8. A lone surrogate or an input
        // exceeding the compiler's source limit cannot have a grant.
        let source = String::from_utf16(units).map_err(|_| Stop::SYNTAX_ERROR)?;
        if source.len() > MAX_SOURCE_BYTES {
            return Err(Stop::SYNTAX_ERROR);
        }
        self.charge(1)?;
        let invalid_grant = |error| match error {
            ProgramError::Ungranted => Stop::SYNTAX_ERROR,
            ProgramError::Store(error) => error.into(),
            _ => invalid_code("invalid compartment Script grant"),
        };
        // Verify every resolved binding and charge the same work even when the
        // executable also appears in the closure cache.
        let code = if self.meter_artifact_loads {
            let grant = resolve_grant(self.heap.group(), target.id, &source, self.profile)
                .map_err(invalid_grant)?;
            let len =
                read_artifact_len(self.heap.group(), grant.identity()).map_err(invalid_grant)?;
            self.charge_units(len)?;
            grant.read(self.heap.group()).map_err(invalid_grant)?
        } else {
            let code = read_granted_code(self.heap.group(), target.id, &source, self.profile)
                .map_err(invalid_grant)?;
            self.charge_units(code.bytes.len())?;
            code
        };
        let program = self.compartment_program(code)?;
        let code = program
            .identity()
            .ok_or_else(|| invalid_code("missing admitted compartment Script identity"))?;
        self.code_cache.insert(code, Rc::clone(&program));
        let frame = Frame::new(
            target.id,
            target.global,
            Value::Object(target.global),
            Some(code),
            Vec::new(),
        );
        let caller = mem::replace(&mut self.frame, frame);
        let caller_script = mem::replace(
            &mut self.script_association,
            ActiveScript::Unbound {
                code,
                compartment: target.id,
            },
        );
        let completion = self.execute(&program, 0);
        self.frame = caller;
        self.script_association = caller_script;
        completion
    }

    fn compartment_program(
        &mut self,
        code: GrantedCode,
    ) -> VmResult<Rc<crate::compiler::ScriptProgram>> {
        let invalid = |_| invalid_code("invalid admitted compartment Script");
        if !self.profile.supports_bigint_primitive() {
            return code.verify(self.profile).map(Rc::new).map_err(invalid);
        }

        // Only programs verified and charged by this delivery are in the
        // cache. Authenticate the current source binding even on a hit.
        if let Some(program) = self.code_cache.get(&code.identity()) {
            code.authenticate().map_err(invalid)?;
            return Ok(Rc::clone(program));
        }

        let mut depleted = false;
        let program = code.verify_with_bigint_debit(self.profile, |width| {
            if self.charge(width).is_err() {
                depleted = true;
                return Err(WireError::Bounds);
            }
            Ok(())
        });
        if depleted {
            return Err(Stop::Fuel);
        }
        program.map(Rc::new).map_err(invalid)
    }
}
