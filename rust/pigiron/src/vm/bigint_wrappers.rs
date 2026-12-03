//! BigInt wrapper creation and branded value acquisition.

use super::{Stop, Vm, VmResult};
use crate::{
    heap::{
        bigint_wrapper::{decode_slot, wrapper_key, MAX_SLOT_BYTES, WRAPPER_KEY_BYTES},
        BigInt, ObjectKind, Value, BIGINT_TAG,
    },
    store::{problem, StoreErrorKind, StoreGroup},
};

impl<G: StoreGroup> Vm<'_, G> {
    // req: BIGINT-OBJECT-BOX-1, BIGINT-OBJECT-WORK-1
    pub(super) fn box_bigint(&mut self, value: &BigInt) -> VmResult<Value> {
        if !self.profile.has_bigint_objects() {
            return Err(Stop::UNSUPPORTED);
        }
        self.charge(1)?;
        self.charge((WRAPPER_KEY_BYTES + 2 * (1 + value.len())) as u64)?;
        Ok(Value::Object(self.heap.allocate_bigint_wrapper(value)?))
    }

    // req: BIGINT-OBJECT-BRAND-1, BIGINT-OBJECT-WORK-1
    pub(super) fn this_bigint_value(&mut self, receiver: &Value) -> VmResult<BigInt> {
        self.charge(1)?;
        match receiver {
            Value::BigInt(value) => Ok(value.clone()),
            Value::Object(id) if self.checked_kind(*id)? == ObjectKind::BigIntWrapper => {
                let slot = self
                    .read_bigint_record(&wrapper_key(*id), MAX_SLOT_BYTES, |point| {
                        if point.byte(0)? != Some(BIGINT_TAG) {
                            return Err(problem(
                                StoreErrorKind::Corrupt,
                                "invalid BigIntData type",
                            ));
                        }
                        Ok(point.len())
                    })?
                    .ok_or_else(|| problem(StoreErrorKind::Corrupt, "missing BigIntData"))?;
                Ok(decode_slot(&slot)?)
            }
            _ => Err(Stop::TYPE_ERROR),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        compiler::ScriptProfile,
        heap::Heap,
        store::{MemoryStore, PointKey, Space, Store},
        vm::{create_bigint_objects_compartment, promises::ActiveScript, Frame, FuelAccounting},
    };

    #[test]
    fn wrapper_debits_allocation_before_refusing_companion_write() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bigint_objects_compartment(&mut group, 1, &[]).unwrap();
        let counter = PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        };
        let prior = group.read(std::slice::from_ref(&counter)).unwrap();
        group.begin_delivery().unwrap();
        let profile = ScriptProfile::BigIntObjects57;
        let mut vm = Vm {
            heap: Heap::new(&mut group),
            frame: Frame::new(
                1,
                crate::heap::ObjectId::from_bytes(1_u64.to_be_bytes()),
                Value::Undefined,
                None,
                Vec::new(),
            ),
            call_depth: 0,
            private_live_owners: Default::default(),
            active_array_iterators: Vec::new(),
            executing_generators: Vec::new(),
            aggregate_error_list: Default::default(),
            reflect_list: Default::default(),
            descriptor_keys: Default::default(),
            json_usage: Default::default(),
            code_cache: Default::default(),
            meter_artifact_loads: false,
            fuel: FuelAccounting {
                schedule: profile.schedule(),
                initial: 1,
                consumed: 0,
                remaining: 1,
            },
            profile,
            script_association: ActiveScript::Bound(None),
            output_records: 0,
            output_bytes: 0,
        };
        assert!(matches!(
            vm.box_bigint(&BigInt::from_payload(&[0]).unwrap()),
            Err(Stop::Fuel)
        ));
        assert_eq!((vm.fuel.consumed, vm.fuel.remaining), (1, 0));
        assert_eq!(vm.heap.group().read(&[counter]).unwrap(), prior);
    }
}
