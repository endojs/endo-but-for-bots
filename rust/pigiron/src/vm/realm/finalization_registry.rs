//! Native FinalizationRegistry construction and active-cell operations.

use crate::{
    heap::{weak::WeakKey, Native},
    vm::native::argument,
};

use super::{ObjectId, ObjectKind, Stop, StoreGroup, Value, Vm, VmResult};

const PROTOTYPE: &str = "FinalizationRegistry.prototype";

impl<G: StoreGroup> Vm<'_, G> {
    // req: FINALIZE68-OWNER-1, FINALIZE68-WORK-1
    pub(super) fn construct_finalization_registry(
        &mut self,
        new_target: Option<&Value>,
        callback: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let new_target = new_target.ok_or(Stop::TYPE_ERROR)?;
        if !self.is_callable(callback)? {
            return Err(Stop::TYPE_ERROR);
        }
        let realm = self.frame.compartment;
        let prototype = self.native_allocation_prototype(new_target, PROTOTYPE)?;
        self.charge(2)?;
        let prototype = if prototype == self.realm_intrinsic(PROTOTYPE) {
            None
        } else {
            // Pay the ordinary prototype-override cost before staging it.
            self.charge(1)?;
            if let Value::Native(Native::ByteOut { identity, tag }) = &prototype {
                self.endowment_home(*identity, *tag)?;
            }
            Some(&prototype)
        };
        Ok(Value::Object(self.heap.allocate_finalization_registry(
            realm, callback, prototype,
        )?))
    }

    fn finalization_receiver(&mut self, receiver: &Value) -> VmResult<ObjectId> {
        self.charge(1)?;
        let Value::Object(id) = *receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.heap.raw_kind(id)? != ObjectKind::FinalizationRegistry {
            return Err(Stop::TYPE_ERROR);
        }
        Ok(id)
    }

    fn finalization_weak_key(&mut self, value: &Value) -> VmResult<WeakKey> {
        self.charge(1)?;
        if matches!(value, Value::DynamicSymbol(_)) {
            self.charge(1)?;
        }
        self.heap.weak_key(value)?.ok_or(Stop::TYPE_ERROR)
    }

    // req: FINALIZE68-OPS-1, FINALIZE68-WORK-1
    pub(super) fn finalization_register(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        let owner = self.finalization_receiver(receiver)?;
        let target = argument(args, 0);
        let key = self.finalization_weak_key(target)?;
        let held = argument(args, 1);
        if same_weak_identity(target, held) {
            return Err(Stop::TYPE_ERROR);
        }
        let token = match argument(args, 2) {
            Value::Undefined => None,
            token => Some(self.finalization_weak_key(token)?),
        };
        self.charge(if token.is_some() { 5 } else { 4 })?;
        let width = self.heap.weak_value_width(held)?;
        self.charge((width as u64).div_ceil(128))?;
        self.heap
            .finalization_register(owner, &key, token.as_ref(), held, width)?;
        Ok(Value::Undefined)
    }

    // req: FINALIZE68-OPS-1, FINALIZE68-WORK-1
    pub(super) fn finalization_unregister(
        &mut self,
        receiver: &Value,
        token: &Value,
    ) -> VmResult<Value> {
        let owner = self.finalization_receiver(receiver)?;
        let token = self.finalization_weak_key(token)?;
        let range = self.heap.finalization_token_range(owner, &token)?;
        let mut after = None;
        loop {
            self.charge(2)?;
            let Some(hit) = self.heap.finalization_seek(&range, after)? else {
                return Ok(Value::Bool(after.is_some()));
            };
            self.charge(4)?;
            after = Some(self.heap.finalization_delete(&range, hit)?);
        }
    }
}

// The target has already qualified as a weak identity. Comparison therefore
// need not inspect a held referent or perform numeric or string equality work.
fn same_weak_identity(target: &Value, held: &Value) -> bool {
    match (target, held) {
        (Value::Native(left), Value::Native(right)) => {
            left == right
                || left
                    .intrinsic_identity()
                    .is_some_and(|id| Some(id) == right.intrinsic_identity())
        }
        _ => target == held,
    }
}
