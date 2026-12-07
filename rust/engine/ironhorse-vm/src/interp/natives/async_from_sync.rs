//! `%AsyncFromSyncIteratorPrototype%` (ES2025 27.1.6): the async iterator
//! `for await` and an async generator's `yield*` drive when the operand has
//! a sync iterator and no `@@asyncIterator`.
use super::super::*;

/// The [`IterState::kind`] of an async-from-sync wrapper. As for
/// `%WrapForValidIteratorPrototype%`'s kind 8, `iterable` is the sync
/// iterator and `result` an arena holder of its cached `next` method, so the
/// existing iterator GC edges and snapshot row carry the record.
pub(in crate::interp) const ASYNC_FROM_SYNC_ITERATOR_KIND: u8 = 15;

impl Interp {
    /// CreateAsyncFromSyncIterator (ES2025 27.1.6.1): read the sync
    /// iterator's `next` once, as GetIteratorFromMethod does, and wrap the
    /// record in an object inheriting `%AsyncFromSyncIteratorPrototype%`.
    pub(in crate::interp) fn make_async_from_sync_iterator(
        &mut self,
        code: &[u8],
        iterator: Slot,
    ) -> Result<Slot, Step> {
        let Payload::Reference(sync) = iterator.value else {
            return Err(self.catchable_type_error_msg("iterator: not an object".into()));
        };
        let next_id = self.intern_static_key("next");
        let next = self.mop_get(code, sync, next_id, iterator)?;
        self.meter.tick_slot_alloc();
        let next_holder = self.slots.alloc(Slot::of(next.kind, next.value));
        self.meter.tick_slot_alloc();
        let wrapper = self
            .slots
            .alloc(Slot::instance(self.async_from_sync_iterator_proto));
        self.iterators.insert(
            wrapper,
            IterState {
                iterable: sync,
                index: 0,
                kind: ASYNC_FROM_SYNC_ITERATOR_KIND,
                coll_seq: 0,
                generation: 0,
                result: next_holder,
                done: false,
                enum_keys: std::rc::Rc::default(),
                str_bytes: std::rc::Rc::default(),
                enum_visited: None,
            },
        );
        Ok(Slot::of(Kind::Reference, Payload::Reference(wrapper)))
    }

    /// `%AsyncFromSyncIteratorPrototype%.next/return/throw` (ES2025
    /// 27.1.6.2.1-3). Each answers a fresh `%Promise%`; an abrupt completion
    /// before the continuation registers its reaction rejects that promise
    /// (IfAbruptRejectPromise) rather than throwing.
    #[inline(never)]
    pub(in crate::interp) fn async_from_sync_iterator_method(
        &mut self,
        m: NativeMethod,
        code: &[u8],
        this: Slot,
        argc: usize,
        arg0: Slot,
    ) -> Result<Slot, Step> {
        self.meter.tick_builtin();
        let (promise, resolve, reject) = self.new_promise_capability();
        let promise = Slot::of(Kind::Reference, Payload::Reference(promise));
        // The capability must stay reachable while guest code runs.
        let root_sp = self.stack.len();
        self.stack.extend([promise, resolve, reject, this]);
        let outcome = self.native_try(|machine| {
            machine.async_from_sync_step(m, code, this, argc, arg0, resolve, reject)
        });
        self.stack.truncate(root_sp);
        if let Err(thrown) = outcome? {
            self.reject_via_function(reject, thrown)?;
        }
        Ok(promise)
    }

    #[allow(clippy::too_many_arguments)]
    fn async_from_sync_step(
        &mut self,
        m: NativeMethod,
        code: &[u8],
        this: Slot,
        argc: usize,
        arg0: Slot,
        resolve: Slot,
        reject: Slot,
    ) -> Result<(), Step> {
        let state = match this.value {
            Payload::Reference(r) if this.kind == Kind::Reference => self
                .iterators
                .get(&r)
                .filter(|state| state.kind == ASYNC_FROM_SYNC_ITERATOR_KIND)
                .map(|state| (state.iterable, state.result)),
            _ => None,
        };
        let Some((sync, next_holder)) = state else {
            return Err(self.catchable_type_error_msg("this: not an iterator".into()));
        };
        let iterator = Slot::of(Kind::Reference, Payload::Reference(sync));
        let value = [arg0];
        let args: &[Slot] = if argc > 0 { &value } else { &[] };
        let (result, close_on_rejection) = match m {
            NativeMethod::AsyncFromSyncIteratorNext => {
                let next = self.slots.get(next_holder);
                (self.call_any(code, next, iterator, args)?, true)
            }
            NativeMethod::AsyncFromSyncIteratorReturn => {
                let return_id = self.intern_static_key("return");
                let method = self.mop_get(code, sync, return_id, iterator)?;
                if matches!(method.kind, Kind::Undefined | Kind::Null) {
                    let done = self.new_generator_result(
                        args.first().copied().unwrap_or_else(Slot::undefined),
                        true,
                    );
                    return self.settle_via_function(code, resolve, done);
                }
                (self.call_any(code, method, iterator, args)?, false)
            }
            NativeMethod::AsyncFromSyncIteratorThrow => {
                let throw_id = self.intern_static_key("throw");
                let method = self.mop_get(code, sync, throw_id, iterator)?;
                if matches!(method.kind, Kind::Undefined | Kind::Null) {
                    // The delegation protocol was violated: close the sync
                    // iterator normally, then reject with a TypeError.
                    let return_id = self.intern_static_key("return");
                    let close = self.mop_get(code, sync, return_id, iterator)?;
                    if !matches!(close.kind, Kind::Undefined | Kind::Null) {
                        let closed = self.call_any(code, close, iterator, &[])?;
                        if closed.kind != Kind::Reference {
                            return Err(self.catchable_type_error_msg(
                                "iterator result: not an object".into(),
                            ));
                        }
                    }
                    return Err(self.catchable_type_error_msg("iterator: no throw method".into()));
                }
                (self.call_any(code, method, iterator, &[arg0])?, true)
            }
            _ => unreachable!("not one of the AsyncFromSyncIterator methods"),
        };
        let Payload::Reference(step) = result.value else {
            return Err(self.catchable_type_error_msg("iterator result: not an object".into()));
        };
        if result.kind != Kind::Reference {
            return Err(self.catchable_type_error_msg("iterator result: not an object".into()));
        }
        self.async_from_sync_continuation(
            code,
            step,
            result,
            sync,
            close_on_rejection,
            resolve,
            reject,
        )
    }

    /// AsyncFromSyncIteratorContinuation (ES2025 27.1.6.4): read `done` and
    /// `value`, resolve `value` through `%Promise%`, and settle the
    /// capability with the step rebuilt around the awaited value. While the
    /// iterator is not done and the method may close it, a rejected `value`
    /// closes the sync iterator first.
    #[allow(clippy::too_many_arguments)]
    fn async_from_sync_continuation(
        &mut self,
        code: &[u8],
        step: crate::value::SlotIndex,
        result: Slot,
        sync: crate::value::SlotIndex,
        close_on_rejection: bool,
        resolve: Slot,
        reject: Slot,
    ) -> Result<(), Step> {
        let (value_id, done_id) = self.iterator_result_ids();
        let done = self.mop_get(code, step, done_id, result)?;
        let done = self.truthy(&done);
        let value = self.mop_get(code, step, value_id, result)?;
        let constructor =
            self.intrinsics
                .get("Promise")
                .copied()
                .ok_or(Step::Host(Halt::EngineInvariant(
                    "Promise:missing-constructor",
                )))?;
        let constructor = Slot::of(Kind::Reference, Payload::Reference(constructor));
        let wrapped = self.native_try(|machine| {
            machine.promise_resolve_with_constructor(code, constructor, value)
        })?;
        let wrapped = match wrapped {
            Ok(wrapped) => wrapped,
            Err(thrown) => {
                if !done && close_on_rejection {
                    self.async_from_sync_close_abrupt(code, sync)?;
                }
                return Err(self.raise_js(thrown));
            }
        };
        let Payload::Reference(wrapped_promise) = wrapped.value else {
            return Err(Step::Host(Halt::EngineInvariant(
                "async-from-sync:value-not-a-promise",
            )));
        };
        let on_fulfilled = self.make_async_from_sync_continuation(sync, done, false);
        let on_rejected = if done || !close_on_rejection {
            Slot::undefined()
        } else {
            self.make_async_from_sync_continuation(sync, done, true)
        };
        self.perform_promise_then(wrapped_promise, on_fulfilled, on_rejected, resolve, reject);
        Ok(())
    }

    /// IteratorClose of the sync iterator with a throw completion: `return`
    /// is called when present, and anything it throws or returns is
    /// discarded in favor of the original completion.
    fn async_from_sync_close_abrupt(
        &mut self,
        code: &[u8],
        sync: crate::value::SlotIndex,
    ) -> Result<(), Step> {
        let iterator = Slot::of(Kind::Reference, Payload::Reference(sync));
        let return_id = self.intern_static_key("return");
        let _ = self.native_try(|machine| {
            let close = machine.mop_get(code, sync, return_id, iterator)?;
            if !matches!(close.kind, Kind::Undefined | Kind::Null) {
                machine.call_any(code, close, iterator, &[])?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Mint one anonymous length-1 continuation closure. Its hidden
    /// null-prototype home keeps the sync iterator and the step's `done`; the
    /// promise-function row's polarity says which closure it is.
    fn make_async_from_sync_continuation(
        &mut self,
        sync: crate::value::SlotIndex,
        done: bool,
        rejected: bool,
    ) -> Slot {
        for _ in 0..4 {
            self.meter.tick_slot_alloc();
        }
        let iterator_id = self.intern_static_key("[[AsyncFromSyncIterator]]");
        let done_id = self.intern_static_key("[[AsyncFromSyncDone]]");
        let home = self
            .slots
            .alloc(Slot::instance(crate::value::SlotIndex::NULL));
        self.set_own_unmetered(
            home,
            iterator_id,
            Slot::of(Kind::Reference, Payload::Reference(sync)),
        );
        self.set_own_unmetered(home, done_id, Slot::boolean(done));
        let function = self.alloc_named_method(NativeMethod::AsyncFromSyncContinuation, "", 1);
        self.promise_functions.insert(
            function,
            PromiseFnData {
                promise: home,
                reject: rejected,
                guard: PROMISE_ASYNC_FROM_SYNC_GUARD,
            },
        );
        Slot::of(Kind::Reference, Payload::Reference(function))
    }

    /// Invoke a continuation closure: the fulfilled one answers
    /// CreateIterResultObject(value, done); the rejected one closes the sync
    /// iterator and rethrows the reason.
    pub(in crate::interp) fn call_async_from_sync_continuation(
        &mut self,
        code: &[u8],
        data: PromiseFnData,
        argument: Slot,
    ) -> Result<Slot, Step> {
        let home = Slot::of(Kind::Reference, Payload::Reference(data.promise));
        if data.reject {
            let iterator_id = self.intern_static_key("[[AsyncFromSyncIterator]]");
            let iterator = self.mop_get(code, data.promise, iterator_id, home)?;
            if let Payload::Reference(sync) = iterator.value {
                self.async_from_sync_close_abrupt(code, sync)?;
            }
            return Err(self.raise_js(argument));
        }
        let done_id = self.intern_static_key("[[AsyncFromSyncDone]]");
        let done = self.mop_get(code, data.promise, done_id, home)?;
        let done = self.truthy(&done);
        Ok(self.new_generator_result(argument, done))
    }

    /// GetIterator(`iterable`, sync) for a `for await` whose operand has no
    /// `@@asyncIterator`: `@@iterator` read through [[Get]] and called, its
    /// result required to be an object. When no program text can have
    /// reached the symbol, the intrinsic method is certainly in place and
    /// the dense fast paths build the same iterator.
    pub(in crate::interp) fn for_await_sync_iterator(
        &mut self,
        code: &[u8],
        iterable: Slot,
    ) -> Result<Slot, Step> {
        let symbol_id = self
            .well_known_symbol_property_id("iterator")
            .unwrap_or(crate::value::XS_NO_ID);
        if symbol_id == crate::value::XS_NO_ID
            || matches!(iterable.kind, Kind::Null | Kind::Undefined)
        {
            self.sync_fast_iterator(iterable)
        } else {
            self.sync_iterator_from_method(code, iterable, symbol_id)
        }
    }

    /// GetIterator(sync) through the operand's own `@@iterator`.
    fn sync_iterator_from_method(
        &mut self,
        code: &[u8],
        iterable: Slot,
        symbol_id: u16,
    ) -> Result<Slot, Step> {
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
            let error = self.internal_error("TypeError", "call: not a function".into());
            return Err(self.raise_js(error));
        }
        self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
        let iterator = (self.call_primitive_method(code, method, iterable, &[]))?;
        if iterator.kind != Kind::Reference {
            return Err(self.catchable_type_error_msg("iterator: not an object".into()));
        }
        Ok(iterator)
    }

    /// The dense fast paths of GetIterator(sync), taken only when the
    /// operand's `@@iterator` is certainly the intrinsic one.
    pub(in crate::interp) fn sync_fast_iterator(&mut self, iterable: Slot) -> Result<Slot, Step> {
        match iterable.value {
            Payload::Reference(i) if self.arrays.contains_key(&i) => {
                self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
                Ok(self.make_array_iterator(i, 0))
            }
            Payload::String(off) if iterable.kind == Kind::String => {
                // `for (x of str)` — the string iterator yields each
                // code point. The `fxGetIterator` get + call dispatch
                // is metered identically to the array case; the
                // iterator creation is metered inside the builder.
                let bytes = self.str_content(off).to_vec();
                self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
                Ok(self.make_string_iterator(bytes))
            }
            Payload::Reference(i) if self.collections.contains_key(&i) => {
                // `for (x of map|set)` — the collection's
                // `Symbol.iterator` (Map: `entries` kind 7; Set:
                // `values` kind 6). WeakMap/WeakSet are not
                // iterable (TypeError in XS): self-name. The
                // `fxGetIterator` get + call dispatch is metered
                // identically to the array case; the iterator
                // creation is metered inside the builder.
                let it_kind = match self.collections[&i].kind {
                    CollKind::Map => 7u8,
                    CollKind::Set => 6u8,
                    // A WeakMap or WeakSet has no `@@iterator`.
                    _ => {
                        let error = self.internal_error("TypeError", "call: not a function".into());
                        return Err(self.raise_js(error));
                    }
                };
                self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
                Ok(self.make_collection_iterator(i, it_kind))
            }
            Payload::Reference(i) if self.generators.contains_key(&i) => {
                // `for (x of gen)` — `gen[Symbol.iterator]()` returns
                // the generator itself (%IteratorPrototype%'s
                // `[Symbol.iterator]` is identity); no new iterator is
                // built. The surrounding loop reads `.next` (→
                // `GeneratorNext` via the prototype chain) and drives
                // the {value,done} protocol. The `fxGetIterator`
                // get + identity-`Symbol.iterator` call dispatch is
                // metered as the array case.
                self.meter.tick_raw(FOR_OF_GET_ITERATOR_METERING);
                Ok(iterable)
            }
            // `for (x of null)` / `[...undefined]`: `fxGetIterator`'s
            // `mxToInstance` throws before any method lookup.
            _ if matches!(iterable.kind, Kind::Null | Kind::Undefined) => {
                Err(self.catchable_type_error_msg(cannot_coerce_to_object(iterable.kind)))
            }
            _ => {
                // No iterator protocol at all: XS reaches the
                // call of the absent `Symbol.iterator` method
                // (`fxCallInstance`'s "call: not a function"),
                // raised in-frame so an enclosing `try` in the
                // same activation observes it.
                let error = self.internal_error("TypeError", "call: not a function".into());
                Err(self.raise_js(error))
            }
        }
    }
}
