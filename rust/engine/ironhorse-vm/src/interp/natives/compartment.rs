//! The guest `Compartment` constructor and its prototype members.
//!
//! `fx_Compartment` (`xsModule.c:2864`), scoped in
//! `designs/ironhorse-guest-compartment.md`. Phase 1 is the non-module
//! surface: construction with `globals`/`globalLexicals`/`modules`/`name`
//! option validation, `evaluate`, and the `globalThis` getter. Module loading
//! (`import`, `importNow`, and real `resolveHook`/`importHook` callables) is
//! phase 2 and is gated on threading a referrer through
//! [`crate::ModuleGraph::resolve`], which takes one argument today.
use super::super::*;

/// The `modules` option's per-entry descriptor keys. An own enumerable entry
/// of `modules` must be an object carrying at least one of these, or
/// construction is a `TypeError` -- which is what
/// `test/Compartment/constructor/modules-types.js` checks with `{}`, `[]` and
/// a key-less `Proxy`, all of which are objects and none of which describe a
/// module.
///
/// The list is the union of the descriptor shapes the corpus exercises and the
/// ones `packages/ses/src/module-load.js` recognizes. Phase 1 validates the
/// shape and stores nothing: the entries are not loadable until phase 2 builds
/// the graph, and accepting a descriptor now that nothing can later resolve
/// would be worse than refusing it.
const MODULE_DESCRIPTOR_KEYS: [&str; 6] = [
    "source",
    "namespace",
    "record",
    "specifier",
    "compartment",
    "archive",
];

impl Interp {
    /// `new Compartment(options)`.
    ///
    /// **Arity, not value, decides whether options were supplied.**
    /// `new Compartment()` is the default compartment; `new Compartment(undefined)`
    /// is a `TypeError`, as are `null`, a boolean, a number, a string and a
    /// symbol. `test/Compartment/constructor/options-type.js` pins exactly
    /// that pair, so this reads `argc` rather than testing `arg0` for
    /// `undefined`.
    ///
    /// Each recognized option is read by PRESENCE
    /// ([`Self::mop_has`]), not by truthiness: `{ globals: undefined }` is a
    /// `TypeError` while `{}` is not (`constructor/globals-types.js`). That is
    /// the same discrimination `Error`'s `cause` option gets.
    ///
    /// Metering is allocation-driven -- one `tick_slot_alloc` per slot this
    /// actually allocates -- rather than a calibrated frame constant. XS's own
    /// compartment path is not oracle-measured here, so inventing a constant in
    /// `ironhorse-meter` would assert a calibration nobody performed; the
    /// divergence is recorded rather than papered over.
    pub(in crate::interp) fn construct_compartment(
        &mut self,
        code: &[u8],
        argc: usize,
        options: Slot,
    ) -> Result<Slot, Step> {
        let child_trial = self.native_child_catalog().is_some();
        if !child_trial && (self.meter.delivery.is_some() || self.native_child_history.is_some()) {
            return Err(Step::Host(Halt::Refused("delivery:guest-compartment")));
        }
        let options = if argc == 0 {
            None
        } else {
            match options.value {
                Payload::Reference(inst) if options.kind == Kind::Reference => Some(inst),
                _ => {
                    return Err(self.catchable_type_error_msg(
                        "new Compartment: options is not an object".into(),
                    ))
                }
            }
        };

        // Read every option in the CALLING environment, before the new one
        // exists: an endowment getter is guest code and must run where the
        // guest that supplied it lives, and a `TypeError` from a later option
        // must not leave a half-built environment behind.
        let mut endowments: Vec<(u16, Slot)> = Vec::new();
        let mut lexicals: Vec<(u16, Slot, bool)> = Vec::new();
        if let Some(inst) = options {
            if let Some(globals) = self.compartment_option_object(code, inst, "globals")? {
                endowments = self.compartment_own_enumerable(code, globals)?;
            }
            if let Some(lexical) = self.compartment_option_object(code, inst, "globalLexicals")? {
                lexicals = self.compartment_own_enumerable_writable(code, lexical)?;
            }
            if let Some(modules) = self.compartment_option_object(code, inst, "modules")? {
                self.assert_module_map(code, modules)?;
            }
            // `name` is read and discarded in phase 1: the option is observable
            // as read (a getter runs) but ironhorse has no guest-visible
            // compartment name. `CompartmentOptions::name` is the host-side
            // home for it.
            let name_id = self.intern_static_key_unmetered("name");
            if self.mop_has(code, inst, name_id)? {
                let this = Slot::of(Kind::Reference, Payload::Reference(inst));
                let _ = self.mop_get(code, inst, name_id, this)?;
            }
        }
        let previous = self.current_environment_id();
        // Choose the occurrence after argument getters have returned, so a
        // reentrant construction cannot reuse an occurrence.
        let child = if child_trial {
            let (_, _, next) = self
                .native_child_history
                .expect("active child delivery history");
            if previous != self.realm.global_object() || !(1..=2).contains(&next) {
                return Err(Step::Host(Halt::Refused("delivery:child-creation")));
            }
            Some(next)
        } else {
            None
        };

        // A machine with a guest compartment IS a machine whose compartments
        // share one realm, whatever built it. `Machine` sets this at
        // construction (`new_shared_realm_machine_configured`); a default
        // `Interp::new()` could not have had a compartment before this
        // constructor existed, and now can. Setting it is what makes
        // `compartment_evaluator` mint this environment its own `eval`,
        // `Function` and `Compartment` -- which
        // `prototype/globalThis/defaults.js` observes by identity.
        //
        // Set BEFORE `create_environment` because that is the call whose
        // behaviour it selects. The flag is machine-wide and irreversible in
        // the forward direction, so every construction failure below restores
        // it and discards the provisional environment before returning.
        let shared_before = self.shared_compartments;
        let installed_before = self.installed_names_len;
        self.shared_compartments = true;
        let lease = std::rc::Rc::new(());
        let modules = std::rc::Rc::new(std::cell::RefCell::new(crate::ModuleGraph::default()));
        // `global_names: None` -- the standard set. A guest compartment has no
        // way to name a narrower list, and `global_names` is not attenuation
        // in any case (see `CompartmentEnvironment::global_names`).
        // Allocation-driven metering, as `designs/ironhorse-guest-compartment.md`
        // requires: `create_environment` allocates a global object plus one
        // property per standard global binding. The bound set is every
        // standard global the environment admits, so the count no longer
        // depends on what the crank's source text interned, but it still
        // changes whenever a global is added, so charge what was actually
        // allocated rather than a hand-counted constant. `create_environment`
        // only allocates, so the live-count delta IS the allocation count;
        // charging after the fact costs one environment's overshoot.
        // `create_environment` leaves the NEW environment active. Keep the
        // whole operation -- including that call and the final instance/table
        // commit -- inside one unwind boundary. A ceiling hit during the final
        // instance allocation is just as much a failed construction as a
        // rejected endowment, and a panic inside `create_environment` must
        // still restore the caller-owned profile and installation floor after
        // that helper has cleaned up its partial environment.
        let mut provisional = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let vm = &mut *self;
            let live_before = vm.slots.live_count();
            let global = vm
                .create_environment(None, std::rc::Rc::downgrade(&lease), modules)
                .map_err(Step::Host)?;
            provisional = Some(global);
            for _ in 0..vm.slots.live_count().saturating_sub(live_before) {
                vm.meter.tick_slot_alloc();
            }
            if !child_trial {
                vm.inherit_compiler(previous);
            }
            for (id, value) in endowments {
                vm.meter.tick_slot_alloc(); // the global property
                if !vm.define_global_id(id, value) {
                    return Err(vm.catchable_type_error_msg(
                        "new Compartment: global definition rejected".into(),
                    ));
                }
            }
            for (id, value, writable) in lexicals {
                vm.meter.tick_slot_alloc(); // the lexical cell
                vm.define_global_lexical(id, value, writable);
            }
            vm.meter.tick_slot_alloc(); // the instance
            let instance = vm.slots.alloc(Slot::instance(vm.compartment_proto));
            vm.environment.native_child_id = child;
            vm.guest_compartments.insert(
                instance,
                GuestCompartmentData {
                    global,
                    lease,
                    id: child,
                },
            );
            if let Some(child) = child {
                vm.native_child_history.as_mut().expect("child history").2 = child + 1;
            }
            Ok::<Slot, Step>(Slot::of(Kind::Reference, Payload::Reference(instance)))
        }));

        let committed = matches!(&result, Ok(Ok(_)));
        if let Some(global) = provisional {
            self.switch_environment(previous);
            if !committed {
                self.discard_inactive_environment(global);
            }
        }
        if !committed {
            self.shared_compartments = shared_before;
            self.installed_names_len = installed_before;
        }
        match result {
            Ok(result) => result,
            Err(payload) => match crate::interp::resource_halt(&*payload) {
                Some(halt) => Err(Step::Host(halt)),
                None => std::panic::resume_unwind(payload),
            },
        }
    }

    /// Give a freshly created compartment the calling environment's compiler,
    /// so `evaluate` inside it reaches the same source-compilation service the
    /// guest that created it was running under.
    ///
    /// Without this a guest compartment's `evaluate` is
    /// `Halt::NotImplemented("eval:no-compiler")` -- a host-shaped refusal for
    /// a purely guest-side operation. The host `Compartment` API installs a
    /// compiler explicitly (`Compartment::set_source_compiler`); a guest
    /// compartment has no embedder to ask, so it inherits.
    fn inherit_compiler(&mut self, previous: crate::value::SlotIndex) {
        let inherited = self.environment_context(previous).and_then(|env| {
            env.source_compiler.as_ref().cloned().or_else(|| {
                env.shared_compiler
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
            })
        });
        if let Some(compiler) = inherited {
            self.environment.compiler_required = true;
            self.environment.shared_compiler = Some(std::rc::Rc::downgrade(&compiler));
            if let Some(registry) = self.compiler_registry.upgrade() {
                registry
                    .borrow_mut()
                    .entry(self.environment.global_obj)
                    .or_insert(compiler);
            }
        }
    }

    /// Read one option by presence and require it to be an object.
    ///
    /// `Ok(None)` means the key is absent, which is always allowed;
    /// `Ok(Some(inst))` is the object. A present non-object -- `undefined`
    /// included -- is a `TypeError`.
    fn compartment_option_object(
        &mut self,
        code: &[u8],
        options: crate::value::SlotIndex,
        name: &'static str,
    ) -> Result<Option<crate::value::SlotIndex>, Step> {
        let id = self.intern_static_key_unmetered(name);
        if !self.mop_has(code, options, id)? {
            return Ok(None);
        }
        let this = Slot::of(Kind::Reference, Payload::Reference(options));
        let value = self.mop_get(code, options, id, this)?;
        match value.value {
            Payload::Reference(inst) if value.kind == Kind::Reference => Ok(Some(inst)),
            _ => {
                Err(self
                    .catchable_type_error_msg(format!("new Compartment: {name} is not an object")))
            }
        }
    }

    /// The own enumerable STRING-keyed properties of an option object, read
    /// once each, in own-key order.
    ///
    /// Inherited, non-enumerable and symbol-keyed properties are never read --
    /// `constructor/globals-properties.js` counts exactly that with its
    /// `neverCount`, using a prototype accessor, a non-enumerable accessor and
    /// a `Symbol()` key. A getter among the copied keys runs ONCE per
    /// compartment (`getterCount === 2` across two constructions), and the
    /// source object's setter never runs (`setterCount === 0`) because the
    /// value is copied into the new global rather than aliased.
    fn compartment_own_enumerable(
        &mut self,
        code: &[u8],
        source: crate::value::SlotIndex,
    ) -> Result<Vec<(u16, Slot)>, Step> {
        let mut out = Vec::new();
        for key in self.mop_own_keys(code, source)? {
            if key.kind == Kind::Symbol {
                continue;
            }
            let read = self.to_read_key(code, key)?;
            let Some(descriptor) = self.mop_get_own_property_read(code, source, read)? else {
                continue;
            };
            if descriptor.enumerable != Some(true) {
                continue;
            }
            let read = self.refresh_read_key(read);
            let this = Slot::of(Kind::Reference, Payload::Reference(source));
            let value = self.mop_get_read(code, source, read, this)?;
            let read = self.refresh_read_key(read);
            let id = self.read_key_intern(read)?;
            out.push((id, value));
        }
        Ok(out)
    }

    /// As [`Self::compartment_own_enumerable`], plus each name's writability
    /// taken from the source descriptor -- `fx_Compartment`'s `globalLexicals`
    /// reading (`xsModule.c:3030`), where a non-writable source property
    /// becomes a `const` binding in the compartment.
    ///
    /// An accessor property is writable when it has a setter. The VALUE is
    /// still the getter's result, read once, so the compartment's copy is a
    /// plain binding and not a live alias.
    fn compartment_own_enumerable_writable(
        &mut self,
        code: &[u8],
        source: crate::value::SlotIndex,
    ) -> Result<Vec<(u16, Slot, bool)>, Step> {
        let mut out = Vec::new();
        for key in self.mop_own_keys(code, source)? {
            if key.kind == Kind::Symbol {
                continue;
            }
            let read = self.to_read_key(code, key)?;
            let Some(descriptor) = self.mop_get_own_property_read(code, source, read)? else {
                continue;
            };
            if descriptor.enumerable != Some(true) {
                continue;
            }
            let writable = if descriptor.is_accessor() {
                descriptor.set.is_some()
            } else {
                descriptor.writable == Some(true)
            };
            let read = self.refresh_read_key(read);
            let this = Slot::of(Kind::Reference, Payload::Reference(source));
            let value = self.mop_get_read(code, source, read, this)?;
            let read = self.refresh_read_key(read);
            let id = self.read_key_intern(read)?;
            out.push((id, value, writable));
        }
        Ok(out)
    }

    /// Every own enumerable entry of the `modules` option must describe a
    /// module. See [`MODULE_DESCRIPTOR_KEYS`].
    fn assert_module_map(
        &mut self,
        code: &[u8],
        modules: crate::value::SlotIndex,
    ) -> Result<(), Step> {
        for key in self.mop_own_keys(code, modules)? {
            if key.kind == Kind::Symbol {
                continue;
            }
            let read = self.to_read_key(code, key)?;
            let Some(descriptor) = self.mop_get_own_property_read(code, modules, read)? else {
                continue;
            };
            if descriptor.enumerable != Some(true) {
                continue;
            }
            let read = self.refresh_read_key(read);
            let this = Slot::of(Kind::Reference, Payload::Reference(modules));
            let value = self.mop_get_read(code, modules, read, this)?;
            let entry = match value.value {
                Payload::Reference(inst) if value.kind == Kind::Reference => inst,
                _ => {
                    return Err(self.catchable_type_error_msg(
                        "new Compartment: module descriptor is not an object".into(),
                    ))
                }
            };
            let mut recognized = false;
            for name in MODULE_DESCRIPTOR_KEYS {
                let id = self.intern_static_key_unmetered(name);
                if self.mop_has(code, entry, id)? {
                    recognized = true;
                    break;
                }
            }
            if !recognized {
                return Err(self.catchable_type_error_msg(
                    "new Compartment: unrecognized module descriptor".into(),
                ));
            }
        }
        Ok(())
    }

    /// The branded receiver of a `Compartment.prototype` member, or a
    /// `TypeError`.
    ///
    /// Membership in [`Interp::guest_compartments`] is the brand, exactly as
    /// `collections` brands a `Map`. Duck-typing would let
    /// `Compartment.prototype.evaluate.call({})` reach the environment switch.
    fn compartment_of(
        &mut self,
        this: Slot,
        member: &'static str,
    ) -> Result<crate::value::SlotIndex, Step> {
        match this.value {
            Payload::Reference(inst)
                if this.kind == Kind::Reference && self.guest_compartments.contains_key(&inst) =>
            {
                Ok(inst)
            }
            _ => Err(self.catchable_type_error_msg(format!(
                "Compartment.prototype.{member}: not a compartment"
            ))),
        }
    }

    /// `get Compartment.prototype.globalThis`.
    pub(in crate::interp) fn compartment_global_this(&mut self, this: Slot) -> Result<Slot, Step> {
        let instance = self.compartment_of(this, "globalThis")?;
        let global = self.guest_compartments[&instance].global;
        Ok(Slot::of(Kind::Reference, Payload::Reference(global)))
    }

    /// Run a Script in the branded receiver's environment. The child trial
    /// accepts exact verified mappings. The legacy bridge coerces and compiles
    /// its source. Both restore the caller's environment on guest completion.
    pub(in crate::interp) fn compartment_evaluate(
        &mut self,
        code: &[u8],
        this: Slot,
        source: Slot,
    ) -> Result<Slot, Step> {
        if self.native_child_history.is_some() {
            return self.evaluate_mapped_child(this, source);
        }
        let (units, previous) = self.enter_compartment_evaluate(code, this, source)?;
        // Compartment source is always strict: `fxPrepareCompartmentFunction`
        // compiles the compartment's evaluators in strict mode, and every
        // corpus case that reaches `evaluate` is `onlyStrict`.
        let result = self.eval_source(&units, true);
        self.leave_compartment_evaluate(previous);
        result
    }

    #[inline(never)]
    fn evaluate_mapped_child(&mut self, this: Slot, source: Slot) -> Result<Slot, Step> {
        let instance = self.compartment_of(this, "evaluate")?;
        let (Kind::String, Payload::String(offset)) = (source.kind, source.value) else {
            return Err(self.catchable_type_error_msg("source must be a String".into()));
        };
        let raw = crate::aot::mapped_script_lookup_raw(self.str_len(offset))
            .map_err(|_| self.catchable_range_error_msg("source too long".into()))?;
        self.charge_and_check(raw)?;
        let Some(catalog) = self.native_child_catalog() else {
            return Err(self.native_child_source_refusal());
        };
        let units = self.str_units(offset);
        let child = &self.guest_compartments[&instance];
        let global = child.global;
        let Some(id) = child.id else {
            return Err(self.native_child_source_refusal());
        };
        if self
            .environment_context(global)
            .and_then(|env| env.native_child_id)
            != Some(id)
        {
            return Err(self.native_child_source_refusal());
        }
        let Some(script) = catalog.lookup(id, &units) else {
            return Err(self.native_child_source_refusal());
        };
        let previous = self.current_environment_id();
        self.activate_environment(global).map_err(Step::Host)?;
        let result = self.run_mapped_child_script(script.bytecode, script.names);
        self.leave_compartment_evaluate(previous);
        result
    }

    /// The set-up of [`Self::compartment_evaluate`]: find the compartment,
    /// coerce the source and switch to the compartment's environment,
    /// returning the source and the environment to restore. It and
    /// [`Self::leave_compartment_evaluate`] run out of line: switching
    /// environments moves a whole environment through the frame, and the
    /// frame a nested evaluation holds should be only the call's.
    #[inline(never)]
    fn enter_compartment_evaluate(
        &mut self,
        code: &[u8],
        this: Slot,
        source: Slot,
    ) -> Result<(Vec<u16>, crate::SlotIndex), Step> {
        let instance = self.compartment_of(this, "evaluate")?;
        let global = self.guest_compartments[&instance].global;
        let units = self.to_string_units(code, source)?;
        let previous = self.current_environment_id();
        self.activate_environment(global).map_err(Step::Host)?;
        Ok((units, previous))
    }

    /// Restore the environment [`Self::enter_compartment_evaluate`] left.
    #[inline(never)]
    fn leave_compartment_evaluate(&mut self, previous: crate::SlotIndex) {
        self.switch_environment(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct UnusedCompiler;

    impl crate::SourceCompiler for UnusedCompiler {
        fn compile_source(
            &self,
            _source: &str,
            _strict: bool,
            _raw_budget: u64,
            _charge: &mut dyn FnMut(u64) -> bool,
        ) -> Result<crate::CompiledSource, crate::SourceCompileError> {
            unreachable!("the allocation rollback test never evaluates source")
        }
    }

    #[test]
    fn every_compartment_allocation_failure_rolls_back_the_transaction() {
        let mut saw_failure = false;
        let mut saw_success = false;

        for allowance in 0..=256 {
            let mut interp = Interp::new();
            let registry = std::rc::Rc::new(crate::compartment::CompilerRegistry::default());
            interp.attach_compiler_registry(&registry);
            interp.set_source_compiler(std::rc::Rc::new(UnusedCompiler));
            let previous = interp.current_environment_id();
            let installed_before = interp.installed_names_len;
            let ceiling = interp.slots.capacity() + allowance;
            interp.set_slot_ceiling(ceiling).unwrap();

            match interp.construct_compartment(&[], 0, Slot::undefined()) {
                Ok(_) => {
                    saw_success = true;
                    break;
                }
                Err(Step::Host(Halt::HeapExhausted)) => saw_failure = true,
                Err(other) => panic!("unexpected construction result: {other:?}"),
            }

            assert_eq!(interp.current_environment_id(), previous);
            assert_eq!(interp.live_environment_ids().len(), 1);
            assert!(interp.guest_compartments.is_empty());
            assert!(registry.borrow().is_empty());
            assert!(!interp.shared_compartments);
            assert_eq!(interp.installed_names_len, installed_before);
        }

        assert!(saw_failure, "the ceiling sweep must exercise rollback");
        assert!(
            saw_success,
            "the ceiling sweep must reach a committed construction"
        );
    }
}
