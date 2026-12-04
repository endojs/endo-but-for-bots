//! Native weak collection construction and point operations.
use super::{is_object, ObjectKind, PropertyKey, Stop, StoreGroup, Value, Vm, VmResult};

use crate::{heap::Heap, vm::native::argument};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum WeakBrand {
    Map,
    Set,
}

impl WeakBrand {
    fn kind(self) -> ObjectKind {
        match self {
            Self::Map => ObjectKind::WeakMap,
            Self::Set => ObjectKind::WeakSet,
        }
    }

    fn prototype(self) -> &'static str {
        match self {
            Self::Map => "WeakMap.prototype",
            Self::Set => "WeakSet.prototype",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum WeakOperation {
    Get,
    Has,
    Insert,
    Delete,
}

impl<G: StoreGroup> Vm<'_, G> {
    // req: WEAK-CONSTRUCT-1, WEAK-METER-1
    pub(super) fn construct_weak(
        &mut self,
        brand: WeakBrand,
        new_target: Option<&Value>,
        iterable: &Value,
    ) -> VmResult<Value> {
        self.charge(1)?;
        let new_target = new_target.ok_or(Stop::TYPE_ERROR)?;
        let prototype = self.native_allocation_prototype(new_target, brand.prototype())?;
        self.charge(1)?;
        let id = self.heap.allocate(brand.kind())?;
        self.install_native_prototype(id, Some(&prototype), brand.prototype())?;
        let collection = Value::Object(id);
        if matches!(iterable, Value::Null | Value::Undefined) {
            return Ok(collection);
        }

        let method_name = match brand {
            WeakBrand::Map => "set",
            WeakBrand::Set => "add",
        };
        self.charge(1)?;
        let adder = self.iterator_get(&collection, &PropertyKey::from(method_name))?;
        if !self.is_callable(&adder)? {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let mut iterator = self.get_iterator(iterable)?;
        loop {
            self.charge(1)?;
            let Some(entry) = self.iterator_step_value(&mut iterator)? else {
                return Ok(collection);
            };
            let result = (|| {
                if brand == WeakBrand::Map {
                    if !is_object(&entry) {
                        return Err(Stop::TYPE_ERROR);
                    }
                    self.charge(1)?;
                    let key = self.iterator_get(&entry, &PropertyKey::from("0"))?;
                    self.charge(1)?;
                    let value = self.iterator_get(&entry, &PropertyKey::from("1"))?;
                    self.charge(1)?;
                    self.call(&collection, &adder, &[key, value])
                } else {
                    self.charge(1)?;
                    self.call(&collection, &adder, &[entry])
                }
            })();
            if let Err(stop) = result {
                return self.iterator_close(&mut iterator, Err(stop));
            }
        }
    }

    // req: WEAK-KEY-1, WEAK-POINT-1, WEAK-BOUNDS-1, WEAK-METER-1
    pub(super) fn weak_point(
        &mut self,
        brand: WeakBrand,
        op: WeakOperation,
        receiver: &Value,
        args: &[Value],
    ) -> VmResult<Value> {
        self.charge(1)?;
        let Value::Object(id) = receiver else {
            return Err(Stop::TYPE_ERROR);
        };
        if self.heap.raw_kind(*id)? != brand.kind() {
            return Err(Stop::TYPE_ERROR);
        }
        self.charge(1)?;
        let input = argument(args, 0);
        if matches!(input, Value::DynamicSymbol(_)) {
            self.charge(1)?;
        }
        let Some(key) = self.heap.weak_key(input)? else {
            return match op {
                WeakOperation::Insert => Err(Stop::TYPE_ERROR),
                WeakOperation::Get => Ok(Value::Undefined),
                WeakOperation::Has | WeakOperation::Delete => Ok(Value::Bool(false)),
            };
        };

        self.charge(match op {
            WeakOperation::Get | WeakOperation::Has => 2,
            WeakOperation::Delete | WeakOperation::Insert => 4,
        })?;
        let frame = self.heap.weak_membership_frame(brand.kind(), *id, &key)?;
        if matches!(op, WeakOperation::Get) && frame.is_some() {
            self.charge(1)?;
        }
        let membership = frame
            .as_deref()
            .map(|bytes| Heap::<G>::weak_membership_width(brand.kind(), bytes))
            .transpose()?;
        match op {
            WeakOperation::Get => {
                let Some(bytes) = membership else {
                    return Ok(Value::Undefined);
                };
                self.charge(u64::from(bytes).div_ceil(128))?;
                Ok(self.heap.weak_value(*id, &key, bytes)?)
            }
            WeakOperation::Has => Ok(Value::Bool(membership.is_some())),
            WeakOperation::Delete => {
                if membership.is_some() {
                    self.heap.weak_delete(brand.kind(), *id, &key)?;
                }
                Ok(Value::Bool(membership.is_some()))
            }
            WeakOperation::Insert => {
                if brand == WeakBrand::Map {
                    let value = argument(args, 1);
                    let width = self.heap.weak_value_width(value)?;
                    self.charge((width as u64).div_ceil(128))?;
                    self.heap.weak_set(*id, &key, value)?;
                } else if membership.is_none() {
                    self.heap.weak_add(*id, &key)?;
                }
                Ok(receiver.clone())
            }
        }
    }
}
