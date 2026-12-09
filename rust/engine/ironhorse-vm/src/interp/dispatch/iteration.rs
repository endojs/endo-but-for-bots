//! Iteration opcode semantics.
//! Return transfers unchanged; only the dispatch loop owns catch resumption.
use super::super::*;
use Opcode::*;

impl Interp {
    pub(super) fn dispatch_for_of(&mut self, code: &[u8], op: Opcode) -> Result<(), Step> {
        let iterable = self.pop_checked()?;
        // GetIterator reads `@@iterator` (`@@asyncIterator` for
        // `for await`) through [[Get]] on the operand, or on its
        // wrapper prototype for a primitive, before anything else:
        // a getter and a user method both re-enter the interpreter,
        // and the returned object is then driven by the
        // compiler-emitted `next`/`done`/`value` loop. The dense fast
        // paths below are taken only when no program text can have
        // reached the symbol (its key was never interned), so the
        // intrinsic method is certainly still in place.
        let symbol_name = if op == XS_CODE_FOR_AWAIT_OF {
            "asyncIterator"
        } else {
            "iterator"
        };
        let symbol_id = self
            .well_known_symbol_property_id(symbol_name)
            .unwrap_or(crate::value::XS_NO_ID);
        let custom_iterator = if symbol_id == crate::value::XS_NO_ID
            || matches!(iterable.kind, Kind::Null | Kind::Undefined)
        {
            None
        } else {
            let holder = match iterable.value {
                Payload::Reference(_) if iterable.kind == Kind::Symbol => self.symbol_proto,
                Payload::Reference(instance) => instance,
                Payload::String(_) if iterable.kind == Kind::String => self.string_proto,
                Payload::Integer(_) | Payload::Number(_) => self.number_proto,
                Payload::BigInt(_) => self.bigint_proto,
                _ if iterable.kind == Kind::Boolean => self.boolean_proto,
                _ => crate::value::SlotIndex::NULL,
            };
            let method = if holder.is_null() {
                Slot::undefined()
            } else {
                (self.mop_get(code, holder, symbol_id, iterable))?
            };
            if matches!(method.kind, Kind::Undefined | Kind::Null) {
                // A sync operand with no `@@iterator`: GetMethod gives
                // undefined, and XS calls it (`fxCallInstance`'s "call:
                // not a function"), raised in-frame so an enclosing `try`
                // in the same activation observes it. `for await` falls
                // back to the synchronous iterator below.
                if op != XS_CODE_FOR_AWAIT_OF {
                    let error = self.internal_error("TypeError", "call: not a function".into());
                    return Err(self.raise_js(error));
                }
                None
            } else {
                Some(method)
            }
        };
        if let Some(method) = custom_iterator {
            self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
            let iterator = (self.call_primitive_method(code, method, iterable, &[]))?;
            if iterator.kind != Kind::Reference {
                // GetIterator step 3 (`fxGetIterator`'s
                // "iterator: not an object"), raised in-frame
                // so a `try` in the SAME activation — a
                // generator body around `yield*` — observes it
                // (a returned halt would skip that handler).
                return Err(self.catchable_type_error_msg("iterator: not an object".into()));
            }
            self.push(iterator);
            return Ok(());
        }
        // `for await` with no `@@asyncIterator`: GetIterator(sync) wrapped by
        // CreateAsyncFromSyncIterator (ES2025 7.4.3 step 1.b), whose
        // `next`/`return`/`throw` await each step's `value` and close the
        // sync iterator when that value rejects.
        if op == XS_CODE_FOR_AWAIT_OF {
            let sync = self.for_await_sync_iterator(code, iterable)?;
            let wrapper = self.make_async_from_sync_iterator(code, sync)?;
            self.push(wrapper);
            return Ok(());
        }
        let iterator = self.sync_fast_iterator(iterable)?;
        self.push(iterator);
        Ok(())
    }

    pub(super) fn dispatch_for_in(&mut self, code: &[u8]) -> Result<(), Step> {
        let obj = self.pop_checked()?;
        // XS's `fx_Enumerator` boxes a primitive (`fxToInstance`) and
        // enumerates the wrapper, metered as ToObject's two slots and
        // dispatch: a String wrapper owns its indices, and every other one
        // owns nothing, so its prototype's chain is the enumerable set.
        let native = match obj.kind {
            // `undefined`/`null`: a loop over nothing. XS's `fx_Enumerator`
            // builds the enumerator and returns before collecting a key.
            Kind::Undefined | Kind::Null => {
                let it = self.make_enumerator(code, crate::value::SlotIndex::NULL)?;
                self.push(it);
                return Ok(());
            }
            // A primitive symbol carries `Payload::Reference(desc)` — its
            // description slot, NOT an instance — so it must not be
            // enumerated as an object. Its wrapper's chain is
            // `%Symbol.prototype%`'s, enumerated directly at the cost the
            // enumerator has always charged for it.
            Kind::Symbol if !self.symbol_proto.is_null() => {
                let it = self.make_enumerator(code, self.symbol_proto)?;
                self.push(it);
                return Ok(());
            }
            Kind::Symbol => Some(Native::Symbol),
            Kind::String => Some(Native::String),
            Kind::Integer | Kind::Number => Some(Native::Number),
            Kind::Boolean => Some(Native::Boolean),
            Kind::BigInt => Some(Native::BigInt),
            _ => None,
        };
        let inst = match (native, obj.value) {
            (Some(native), _) => self.box_primitive_to_instance(native, obj),
            (None, Payload::Reference(inst)) if obj.kind == Kind::Reference => inst,
            _ => {
                return Err(Step::Host(Halt::NotImplemented(
                    "for_in:non-object-receiver",
                )))
            }
        };
        let it = self.make_enumerator(code, inst)?;
        self.push(it);
        Ok(())
    }

    pub(super) fn dispatch_to_instance(&mut self) -> Result<(), Step> {
        let top = self.peek_checked()?;
        match top.kind {
            // Already an object — ToObject is identity, no allocation.
            Kind::Reference | Kind::Instance => {}
            // null / undefined → catchable TypeError.
            Kind::Null | Kind::Undefined => {
                return Err(self.catchable_type_error_msg(cannot_coerce_to_object(top.kind)))
            }
            // A `Number`/`Integer`/`Boolean` primitive's ToObject
            // boxes to its `%Number.prototype%`/`%Boolean.prototype%`
            // wrapper. These wrappers carry **no exotic own
            // property** (the wrapped primitive is the internal
            // `[[NumberData]]`/`[[BooleanData]]` slot), so a name
            // resolved against the wrapper — the `with(primitive)`
            // scopable walk — finds nothing own, falls through the
            // prototype chain outward, and matches the oracle
            // exactly. Boxing meters `fxToInstance`'s two `fxNewSlot`
            // allocations (see [`Self::box_primitive_to_instance`]).
            // The opcode replaces the top-of-stack primitive with the
            // wrapper reference in place (XS's `mxToInstance(mxStack)`).
            Kind::Boolean => {
                let inst = self.box_primitive_to_instance(Native::Boolean, top);
                let head = Slot::of(Kind::Reference, Payload::Reference(inst));
                if let Some(t) = self.stack.last_mut() {
                    *t = head;
                } else {
                    self.push(head);
                }
            }
            Kind::Integer | Kind::Number => {
                let inst = self.box_primitive_to_instance(Native::Number, top);
                let head = Slot::of(Kind::Reference, Payload::Reference(inst));
                if let Some(t) = self.stack.last_mut() {
                    *t = head;
                } else {
                    self.push(head);
                }
            }
            // String exotic indices/length are derived from the
            // existing wrapper-data side table by the property and
            // CopyDataProperties seams; they need not be
            // materialized as arena properties. A Symbol wrapper
            // has no exotic own string keys.
            Kind::String => {
                let inst = self.box_primitive_to_instance(Native::String, top);
                let head = Slot::of(Kind::Reference, Payload::Reference(inst));
                if let Some(t) = self.stack.last_mut() {
                    *t = head;
                } else {
                    self.push(head);
                }
            }
            Kind::Symbol => {
                let inst = self.box_primitive_to_instance(Native::Symbol, top);
                let head = Slot::of(Kind::Reference, Payload::Reference(inst));
                if let Some(t) = self.stack.last_mut() {
                    *t = head;
                } else {
                    self.push(head);
                }
            }
            Kind::BigInt => {
                let inst = self.box_primitive_to_instance(Native::BigInt, top);
                let head = Slot::of(Kind::Reference, Payload::Reference(inst));
                if let Some(t) = self.stack.last_mut() {
                    *t = head;
                } else {
                    self.push(head);
                }
            }
            _ => {
                return Err(Step::Host(Halt::NotImplemented(
                    "to_instance:primitive-box",
                )))
            }
        }
        Ok(())
    }
}
