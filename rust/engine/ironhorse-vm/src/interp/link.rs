//! Program names, intrinsic installation, and crank relinking.
use super::*;
use crate::value::SlotIndex;

#[derive(Clone, Copy)]
enum IntrinsicBindingNames<'a> {
    Explicit(&'a [SymbolName]),
    PendingPositional,
    PendingRepeated,
}

const MAX_DEPENDENCY_SPELLING: &str = "symmetricDifference";
const ARRAY_SPECIES_KEYS: &[&str] = &["constructor"];
const SET_RECORD_KEYS: &[&str] = &["size", "has", "keys", "next", "value", "done"];
const PROMISE_COMBINATOR_KEYS: &[&str] =
    &["resolve", "then", "next", "value", "done", "constructor"];
const PROMISE_HANDLER_KEYS: &[&str] = &["then", "constructor"];
const PROMISE_RESOLVE_KEYS: &[&str] = &["constructor", "then"];
const SET_METHOD_KEYS: &[&str] = &[
    "size", "has", "keys", "values", "next", "done", "value", "return",
];
const ITERATOR_HELPER_TRIGGERS: &[&str] = &[
    "map", "filter", "take", "drop", "flatMap", "reduce", "toArray", "forEach", "some", "every",
    "find",
];
const ITERATOR_PROTOCOL_KEYS: &[&str] = &["next", "done", "value", "return"];
const ITERATOR_PROTOCOL_TRIGGERS: &[&str] = &[
    "from",
    "fromEntries",
    "AggregateError",
    "sumPrecise",
    "concat",
];
const COLLECTION_TRIGGERS: &[&str] = &["Map", "Set", "WeakMap", "WeakSet"];
const COLLECTION_KEYS: &[&str] = &["add", "set", "next", "done", "value", "return"];
const GROUP_BY_KEYS: &[&str] = &["next", "done", "value"];
pub(super) const FROM_ASYNC_TRIGGER: &str = "fromAsync";
pub(super) const FROM_ASYNC_KEYS: &[&str] = &["next", "value", "done", "length", "return", "then"];
const ERROR_STACK_TRIGGERS: &[&str] = &[
    "Error",
    "EvalError",
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "TypeError",
    "URIError",
    "AggregateError",
    "SuppressedError",
    "stack",
];
const VALUE_GLOBAL_NAMES: &[&str] = &["undefined", "NaN", "Infinity", "globalThis"];

#[derive(Clone, Copy)]
enum DependencyGroup {
    ArraySpecies,
    SetRecord,
    PromiseCombinator,
    PromiseHandler,
    PromiseResolve,
}

impl DependencyGroup {
    const ALL: [Self; 5] = [
        Self::ArraySpecies,
        Self::SetRecord,
        Self::PromiseCombinator,
        Self::PromiseHandler,
        Self::PromiseResolve,
    ];

    fn spellings(self) -> &'static [&'static str] {
        match self {
            Self::ArraySpecies => &["slice", "concat", "map", "filter"],
            Self::SetRecord => &[
                "union",
                "intersection",
                "difference",
                MAX_DEPENDENCY_SPELLING,
                "isSubsetOf",
                "isSupersetOf",
                "isDisjointFrom",
            ],
            Self::PromiseCombinator => &["all", "allSettled", "race", "any"],
            Self::PromiseHandler => &["catch", "finally"],
            Self::PromiseResolve => &["resolve"],
        }
    }

    fn bit(self) -> u8 {
        1 << (self as u8)
    }

    fn implicit_keys(self) -> &'static [&'static str] {
        match self {
            Self::ArraySpecies => ARRAY_SPECIES_KEYS,
            Self::SetRecord => SET_RECORD_KEYS,
            Self::PromiseCombinator => PROMISE_COMBINATOR_KEYS,
            Self::PromiseHandler => PROMISE_HANDLER_KEYS,
            Self::PromiseResolve => PROMISE_RESOLVE_KEYS,
        }
    }
}

#[derive(Clone, Copy)]
struct PreparedIteratorSurface {
    floor: usize,
    global: SlotIndex,
    rosters: [usize; 7],
    cached_ids: [Option<u16>; 6],
}

/// Classify a positional suffix when the reverse index cannot tell whether a
/// spelling recurs above the floor. Prefilter by encoded length and compare
/// only against the bounded ASCII trigger vocabulary.
fn repeated_suffix_dependencies(names: &[SymbolName]) -> u8 {
    let mut groups = 0;
    for name in names {
        let bytes = name.as_bytes();
        if bytes.len() > MAX_DEPENDENCY_SPELLING.len() {
            continue;
        }
        for group in DependencyGroup::ALL {
            if group
                .spellings()
                .iter()
                .any(|spelling| spelling.as_bytes() == bytes)
            {
                groups |= group.bit();
                break;
            }
        }
    }
    groups
}

#[cfg(test)]
mod pending_dependency_tests {
    use super::*;

    #[test]
    fn dependency_vocabulary_fits_the_byte_limit_and_has_one_group_per_name() {
        let mut seen = std::collections::HashSet::new();
        for group in DependencyGroup::ALL {
            for &spelling in group.spellings() {
                assert!(spelling.is_ascii() && spelling.len() <= MAX_DEPENDENCY_SPELLING.len());
                assert!(seen.insert(spelling));
                assert_eq!(
                    repeated_suffix_dependencies(&[SymbolName::from(spelling)]),
                    group.bit()
                );
            }
        }
    }

    #[test]
    fn repeated_suffix_that_exhausts_during_expansion_preserves_legacy_installation() {
        fn machine() -> Interp {
            let mut vm = Interp::new();
            vm.link_intrinsics(&[]);
            let first = vm.intern_static_key_unmetered("all");
            let mut names = vm.program_symbol_names().to_vec();
            names.push("all".into());
            vm.bind_program_symbols(&names);
            vm.installed_names_len = usize::from(first);
            // Leave one real ID before the symbol floor. Promise combinator
            // expansion inserts resolve, then latches exhaustion at then.
            vm.next_symbol_key_id = u16::try_from(names.len() + 2).unwrap();
            assert!(!vm.symbol_ids.is_positional());
            assert!(!vm.id_space_exhausted);
            vm
        }

        let mut legacy = machine();
        legacy.environment.may_have_unrecorded_global_properties = true;
        legacy.install_pending_intrinsics();
        let mut repeated = machine();
        repeated.install_pending_intrinsics();

        assert!(legacy.id_space_exhausted && repeated.id_space_exhausted);
        assert_eq!(
            legacy.program_symbol_names(),
            repeated.program_symbol_names()
        );
        assert_eq!(legacy.installed_names_len, repeated.installed_names_len);
        for name in ["all", "resolve", "then"] {
            assert_eq!(legacy.symbol_ids.get(name), repeated.symbol_ids.get(name));
        }
        assert_eq!(legacy.meter.raw(), repeated.meter.raw());
        assert_eq!(
            legacy.environment.binding_names,
            repeated.environment.binding_names
        );
    }
}

#[cfg(test)]
mod prepared_iterator_tests {
    use super::*;

    fn locked_machine() -> Interp {
        let mut vm = Interp::new();
        let (code, names) = ironhorse_compile::compile_atoms("lockdown();").unwrap();
        vm.link_intrinsics(&crate::parse_symbols(&names));
        assert!(vm.run(&code).completed);
        assert!(vm.intrinsic_link_slots.prepared_iterator_surface.is_some());
        vm
    }

    #[test]
    fn certified_suffix_updates_the_same_floor_and_global_cache_without_installer_lookup() {
        let mut prepared = locked_machine();
        let mut legacy = locked_machine();
        for machine in [&mut prepared, &mut legacy] {
            machine.intern_key_reserved("readySurfaceNovel");
            assert!(machine.installed_names_len < machine.symbol_names.len());
        }
        let prepared_lookups = prepared.intrinsic_link_slots.lookup_requests.get();
        let legacy_lookups = legacy.intrinsic_link_slots.lookup_requests.get();
        prepared.prepare_pending_intrinsic_keys();
        legacy.install_pending_intrinsics();
        assert_eq!(
            prepared.intrinsic_link_slots.lookup_requests.get(),
            prepared_lookups
        );
        assert_eq!(
            legacy.intrinsic_link_slots.lookup_requests.get(),
            legacy_lookups + 1
        );
        assert_eq!(prepared.installed_names_len, legacy.installed_names_len);
        assert_eq!(
            prepared.environment.globals_caught_up_at,
            legacy.environment.globals_caught_up_at
        );
        assert_eq!(
            prepared.environment.binding_names,
            legacy.environment.binding_names
        );
        assert_eq!(prepared.meter_state(), legacy.meter_state());
    }

    #[cfg(feature = "deterministic-math")]
    fn relink_computed_key_delivery(vm: &mut Interp, source: &str) -> Vec<u8> {
        use ironhorse_compile::{compile_atoms_goal, Goal};
        let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        vm.relink_native_delivery(&code, &crate::parse_symbols(&names))
            .unwrap()
    }

    #[cfg(feature = "deterministic-math")]
    fn run_computed_key_delivery(vm: &mut Interp, code: &[u8]) -> crate::DeliveryOutcome {
        let outcome = vm
            .run_combined_lookup_delivery_controlled(
                code.into(),
                crate::DeliveryLimits {
                    fuel: 1_000_000,
                    max_output_records: 1,
                    max_output_bytes: 1,
                },
                crate::DeliveryControl::default(),
            )
            .unwrap();
        assert_eq!(outcome.completion, crate::DeliveryCompletion::Return);
        outcome
    }

    #[cfg(feature = "deterministic-math")]
    #[test]
    fn computed_name_proof_matches_ordered_install_and_fuel() {
        let mut proved = locked_machine();
        let mut unproved = locked_machine();
        let source = r#"
            globalThis.readyComputedGlobal = 1;
            delete globalThis.readyComputedGlobal;
            const target = {};
            const out = new Uint8Array(1);
            const key = { toString() {
                JSON.parse('{"readyComputedPending":0}');
                return 'readyComputedRuntime';
            } };
            target[key] = 7;
            out[0] = target[key];
            if ('readyComputedGlobal' in globalThis) throw 1;
            emit(out);
        "#;
        for machine in [&mut proved, &mut unproved] {
            machine.install_native_delivery_emit(7).unwrap();
        }
        let proved_code = relink_computed_key_delivery(&mut proved, source);
        let unproved_code = relink_computed_key_delivery(&mut unproved, source);
        assert!(proved
            .intrinsic_link_slots
            .prepared_iterator_surface
            .is_some());
        unproved.invalidate_prepared_iterator_surface();
        let floor = proved.installed_names_floor() as usize;
        assert_eq!(floor, unproved.installed_names_floor() as usize);
        let proved_lookups = proved.intrinsic_link_slots.lookup_requests.get();
        let unproved_lookups = unproved.intrinsic_link_slots.lookup_requests.get();

        let fast = run_computed_key_delivery(&mut proved, &proved_code);
        let ordered = run_computed_key_delivery(&mut unproved, &unproved_code);
        assert_eq!(fast, ordered);
        assert_eq!(fast.outputs[0].bytes, [7]);
        assert_eq!(
            proved.intrinsic_link_slots.lookup_requests.get(),
            proved_lookups
        );
        assert_eq!(
            unproved.intrinsic_link_slots.lookup_requests.get(),
            unproved_lookups + 1
        );
        assert_eq!(
            proved.program_symbol_names(),
            unproved.program_symbol_names()
        );
        let appended: Vec<_> = proved.program_symbol_names()[floor..]
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(appended, ["readyComputedPending", "readyComputedRuntime"]);
        assert_eq!(
            proved.installed_names_floor() as usize,
            floor + appended.len()
        );
        assert_eq!(
            proved.installed_names_floor(),
            unproved.installed_names_floor()
        );
        assert_eq!(
            proved.environment.binding_names,
            unproved.environment.binding_names
        );
        assert_eq!(
            proved.environment.global_props,
            unproved.environment.global_props
        );
        assert_eq!(
            proved.environment.globals_caught_up_at,
            unproved.environment.globals_caught_up_at
        );
    }

    #[cfg(feature = "deterministic-math")]
    #[test]
    fn computed_name_without_proof_installs_pending_method() {
        let mut vm = Interp::new();
        let source = r#"
            const target = { probe: 7 };
            const handler = new Map();
            handler.set(target, 31);
            const proxy = new Proxy(target, handler);
            const out = new Uint8Array(1);
            const key = 'probe';
            JSON.parse('{"get":0}');
            void target[key];
            out[0] = proxy.probe;
            emit(out);
        "#;
        let code = relink_computed_key_delivery(&mut vm, source);
        vm.install_native_delivery_emit(7).unwrap();
        assert!(vm.intrinsic_link_slots.prepared_iterator_surface.is_none());
        assert!(!vm.symbol_ids.contains_key("get"));
        let floor = vm.installed_names_floor();
        let outcome = run_computed_key_delivery(&mut vm, &code);
        assert_eq!(outcome.outputs[0].bytes, [31]);
        assert_eq!(vm.installed_names_floor(), floor + 1);
        assert_eq!(vm.symbol_ids.get("get"), Some(&((floor + 1) as u16)));
    }

    #[test]
    fn shared_reference_machine_skips_standalone_iterator_preparation() {
        let machine = Interp::new_shared_realm_machine();
        assert!(machine.realm.intrinsics().is_locked_down());
        assert!(machine
            .intrinsic_link_slots
            .prepared_iterator_surface
            .is_none());
    }

    #[test]
    fn native_relink_prepares_only_certified_suffixes() {
        let mut proved = locked_machine();
        let mut lower = locked_machine();
        let mut missing = locked_machine();
        lower.installed_names_len -= 1;
        let object_id = *missing.symbol_ids.get("Object").unwrap();
        assert!(missing.environment.binding_names.remove(&object_id));
        missing.environment.may_have_unrecorded_global_properties = true;
        let names = [SymbolName::from("readySurfaceRelink")];
        let code = [Opcode::XS_CODE_END as u8];
        for (machine, expected_lookups) in [(&mut proved, 0), (&mut lower, 1), (&mut missing, 1)] {
            let lookups = machine.intrinsic_link_slots.lookup_requests.get();
            let floor = machine.installed_names_len;
            machine.relink_native_delivery(&code, &names).unwrap();
            assert!(machine.installed_names_len > floor);
            assert_eq!(machine.installed_names_len, machine.symbol_names.len());
            assert_eq!(
                machine.intrinsic_link_slots.lookup_requests.get(),
                lookups + expected_lookups
            );
        }
        assert!(missing.environment.binding_names.contains(&object_id));
        assert_eq!(
            proved.environment.binding_names,
            missing.environment.binding_names
        );
    }

    #[test]
    fn native_relink_installs_pending_method_before_guest_dispatch() {
        let (code, symbols) = ironhorse_compile::compile_atoms(
            "const target = { probe: 7 };
             const handler = new Map();
             handler.set(target, 31);
             new Proxy(target, handler).probe;",
        )
        .unwrap();
        let names = crate::parse_symbols(&symbols);
        let setup = || {
            let mut vm = Interp::new();
            vm.link_intrinsics(&names);
            assert!(!vm.symbol_ids.contains_key("get"));
            vm.intern_key_unmetered("get").unwrap();
            assert!(vm.installed_names_len < vm.symbol_names.len());
            vm
        };
        let mut native = setup();
        let linked = native.relink_native_delivery(&code, &names).unwrap();
        let installed = native.run(&linked);
        assert!(installed.completed);
        assert_eq!(installed.result, "31");

        let skipped = setup().run(&code);
        assert!(skipped.completed);
        assert_eq!(skipped.result, "7");
    }

    #[test]
    fn positional_relink_repairs_special_ids_and_keeps_template_order() {
        fn setup() -> (Interp, u16) {
            let mut vm = Interp::new();
            vm.link_intrinsics(&["anchor".into()]);
            let input = vm.intern_key_unmetered("input").unwrap();
            assert_eq!(vm.regexp_result_ids.input, Some(input));
            assert!(!vm.symbol_ids.contains_key("hasIndices"));
            let anchor = *vm.symbol_ids.get("anchor").unwrap();
            vm.regexp_result_ids.input = Some(anchor);
            vm.prototype_key_id = Some(anchor);
            (vm, input)
        }
        let (mut native, input) = setup();
        let (mut generic, _) = setup();
        let (mut reference, _) = setup();
        // Latch the inverse as nonpositional without leaving a stale
        // mapping. This forces the real historical binder on a matched
        // realm, without exposing a reference mode in the product.
        let anchor = *reference.symbol_ids.get("anchor").unwrap();
        reference.symbol_ids.insert("anchor", 0);
        reference.symbol_ids.insert("anchor", anchor);
        assert!(!reference.symbol_ids.is_positional());
        let before = native.symbol_names.len();
        let (code, symbols) = ironhorse_compile::compile_atoms(
            "function tag(s) { return s[0]; } tag`left`; tag`right`;",
        )
        .unwrap();
        let mut names = crate::parse_symbols(&symbols);
        let surrogate = SymbolName::from_units(&[0xd800]);
        names.extend([
            "hasIndices".into(),
            surrogate.clone(),
            "hasIndices".into(),
            surrogate.clone(),
        ]);
        let linked = native.relink_native_delivery(&code, &names).unwrap();
        for (code, vm) in [
            (generic.relink_crank(&code, &names).unwrap(), &generic),
            (reference.relink_crank(&code, &names).unwrap(), &reference),
        ] {
            assert_eq!(linked, code);
            assert_eq!(native.program_symbol_names(), vm.program_symbol_names());
            assert_eq!(native.installed_names_floor(), vm.installed_names_floor());
            assert_eq!(native.regexp_result_ids.input, vm.regexp_result_ids.input);
            assert_eq!(native.prototype_key_id, vm.prototype_key_id);
            assert_eq!(
                native.regexp_getter_ids.has_indices,
                vm.regexp_getter_ids.has_indices
            );
            assert_eq!(native.slots.records(), vm.slots.records());
        }
        assert_eq!(native.regexp_result_ids.input, Some(input));
        assert_eq!(
            native.prototype_key_id,
            native.symbol_ids.get("prototype").copied()
        );
        assert_eq!(
            native.regexp_getter_ids.has_indices,
            native.symbol_ids.get("hasIndices").copied()
        );
        let history = native.program_symbol_names();
        let suffix = &history[before..];
        let surrogate_position = suffix.iter().position(|name| *name == surrogate).unwrap();
        assert_eq!(suffix[surrogate_position - 1], "hasIndices");
        assert_eq!(
            native.symbol_ids.get(&surrogate),
            Some(&((before + surrogate_position + 1) as u16))
        );
        let site_prefix = SymbolName::from("\0ironhorse-template-site:");
        assert_eq!(
            suffix
                .iter()
                .filter(|name| name.as_bytes().starts_with(site_prefix.as_bytes()))
                .count(),
            2
        );
        assert_eq!(suffix.iter().filter(|name| **name == surrogate).count(), 1);
        assert_eq!(
            suffix.iter().filter(|name| **name == "hasIndices").count(),
            1
        );
    }

    #[test]
    fn append_only_relink_retains_certificate_but_general_binding_invalidates_it() {
        let mut vm = locked_machine();
        let (code, names) = ironhorse_compile::compile_atoms("readySurfaceRelink;").unwrap();
        assert!(!vm.symbol_ids.contains_key("readySurfaceRelink"));
        vm.relink_crank(&code, &crate::parse_symbols(&names))
            .unwrap();
        assert!(vm.intrinsic_link_slots.prepared_iterator_surface.is_some());
        let rebound = vm.program_symbol_names().to_vec();
        vm.bind_program_symbols(&rebound);
        assert!(vm.intrinsic_link_slots.prepared_iterator_surface.is_none());
    }

    #[test]
    fn iterator_surface_rechecks_cached_ids_and_allows_legacy_repairs() {
        let mut vm = locked_machine();
        let expected = vm.then_id.unwrap();
        vm.then_id = None;
        vm.intern_key_reserved("readySurfaceRepair");
        let lookups = vm.intrinsic_link_slots.lookup_requests.get();
        vm.prepare_pending_intrinsic_keys();
        assert_eq!(vm.then_id, Some(expected));
        assert_eq!(vm.intrinsic_link_slots.lookup_requests.get(), lookups + 1);
    }
}

#[cfg(all(test, feature = "deterministic-math"))]
#[derive(Default)]
pub(super) struct RelinkWork {
    pub(super) historical_copies: usize,
    pub(super) historical_probes: usize,
    pub(super) historical_hash_bytes: usize,
    pub(super) artifact_lookups: usize,
    pub(super) novel_appends: usize,
    pub(super) full_rebinds: usize,
}

#[cfg(all(test, feature = "deterministic-math"))]
thread_local! {
    static RELINK_WORK: std::cell::RefCell<RelinkWork> = Default::default();
}

#[cfg(all(test, feature = "deterministic-math"))]
pub(super) fn take_relink_work() -> RelinkWork {
    RELINK_WORK.with_borrow_mut(std::mem::take)
}

#[cfg(test)]
mod intrinsic_link_observation {
    pub(in crate::interp) type LookupRequests = std::cell::Cell<usize>;

    pub(super) fn record(requests: &LookupRequests) {
        requests.set(requests.get() + 1);
    }
}

#[cfg(not(test))]
mod intrinsic_link_observation {
    #[derive(Default)]
    pub(in crate::interp) struct LookupRequests;

    #[inline(always)]
    pub(super) fn record(_: &LookupRequests) {}
}

/// Coordinates allocated by fresh boot, including when restoring a snapshot.
/// These do not keep their targets alive. Linking checks the live metadata
/// because restore can prune it and a guest function can occupy the slot.
pub(super) struct IntrinsicLinkSlots {
    pub(super) typed_array_ctor: SlotIndex,
    pub(super) typed_array_tag_getter: SlotIndex,
    pub(super) promise_species_getter: SlotIndex,
    pub(super) regexp_species_getter: SlotIndex,
    pub(super) array_buffer_species_getter: SlotIndex,
    pub(super) lookup_requests: intrinsic_link_observation::LookupRequests,
    prepared_iterator_surface: Option<PreparedIteratorSurface>,
}

impl Default for IntrinsicLinkSlots {
    fn default() -> Self {
        Self {
            typed_array_ctor: SlotIndex::NULL,
            typed_array_tag_getter: SlotIndex::NULL,
            promise_species_getter: SlotIndex::NULL,
            regexp_species_getter: SlotIndex::NULL,
            array_buffer_species_getter: SlotIndex::NULL,
            lookup_requests: Default::default(),
            prepared_iterator_surface: None,
        }
    }
}

// One vocabulary for positional rebinding and the runtime additive caches.
macro_rules! special_name_ids {
    ($vm:ident, $assign:ident) => {
        $assign!($vm.length_id, "length");
        $assign!($vm.name_id, "name");
        $assign!($vm.value_id, "value");
        $assign!($vm.done_id, "done");
        $assign!($vm.size_id, "size");
        $assign!($vm.byte_length_id, "byteLength");
        $assign!($vm.byte_offset_id, "byteOffset");
        $assign!($vm.buffer_id, "buffer");
        $assign!($vm.then_id, "then");
        $assign!($vm.constructor_id, "constructor");
        $assign!($vm.last_index_id, "lastIndex");
        $assign!($vm.regexp_getter_ids.source, "source");
        $assign!($vm.regexp_getter_ids.flags, "flags");
        $assign!($vm.regexp_getter_ids.global, "global");
        $assign!($vm.regexp_getter_ids.ignore_case, "ignoreCase");
        $assign!($vm.regexp_getter_ids.multiline, "multiline");
        $assign!($vm.regexp_getter_ids.dot_all, "dotAll");
        $assign!($vm.regexp_getter_ids.sticky, "sticky");
        $assign!($vm.regexp_getter_ids.unicode, "unicode");
        $assign!($vm.regexp_getter_ids.has_indices, "hasIndices");
        $assign!($vm.regexp_getter_ids.unicode_sets, "unicodeSets");
        $assign!($vm.regexp_result_ids.index, "index");
        $assign!($vm.regexp_result_ids.input, "input");
        $assign!($vm.regexp_result_ids.groups, "groups");
        $assign!($vm.regexp_result_ids.indices, "indices");
    };
}

impl Interp {
    fn link_function_info(&self, function: SlotIndex) -> Option<&FuncInfo> {
        intrinsic_link_observation::record(&self.intrinsic_link_slots.lookup_requests);
        self.functions.get(&function)
    }

    pub(super) fn linked_typed_array_ctor(&self) -> Option<SlotIndex> {
        let ctor = self.intrinsic_link_slots.typed_array_ctor;
        (self.link_function_info(ctor)?.native == Some(Native::TypedArrayBase)).then_some(ctor)
    }

    fn link_getter(&self, getter: SlotIndex, expected: NativeMethod) -> Option<SlotIndex> {
        (self.link_function_info(getter)?.method == Some(expected)).then_some(getter)
    }

    /// Derive the program-symbol tables and every name-keyed lookup-id cache
    /// from `names` (the decoded `SYMB` atom, `names[k]` = the name of id
    /// `k + 1`): the forward `symbol_names`, the inverse `symbol_ids`, the
    /// name-keyed lookup-id caches (string keys append to the table itself, so a
    /// novel key never collides), and the cached ids
    /// (`length_id`/`name_id`/… and the RegExp getter/result clusters).
    ///
    /// This is a **pure function of `names`** — it touches no arena and reads
    /// no other state — which is exactly why it is factored out of
    /// [`Self::link_intrinsics`]: [`Self::restore_snapshot_state`] calls it
    /// on the restored `symbol_names` to rebuild these tables identically to
    /// boot, without re-running the intrinsic *global-property* installation
    /// (those properties already round-trip inside the restored arena). It is
    /// the derivation that makes the SymbolTables ledger row's "rebuilt at
    /// restore" claim true, and it keeps the two callers from drifting.
    pub(super) fn bind_program_symbols(&mut self, names: &[SymbolName]) {
        self.invalidate_prepared_iterator_surface();
        *self.symbol_names = names.to_vec();
        // A replaced table invalidates the size-keyed catch-up cache.
        self.environment.globals_caught_up_at = None;
        // String keys interned at runtime APPEND to `symbol_names` (see
        // `intern_key`), so `names` here — a restored NAME row included —
        // already carries every string key the heap stores, and ids are
        // always positions. Nothing to seed: the symbol-key counter is
        // top-down and independent.
        self.rebind_special_ids(Some(names));
        // Record the program-local id for every name (first occurrence wins,
        // matching the compiler's numbering), so a native built-in can relink
        // a well-known property name (`message`, `name`, …) to the id the
        // compiler assigned it in this program.
        self.symbol_ids.bind(names);
    }

    // A full bind must read the authoritative positions, even when its
    // historical reverse map contains stale entries. A checked positional
    // append can instead get the same first IDs from the inverse directly.
    fn rebind_special_ids(&mut self, positional_names: Option<&[SymbolName]>) {
        let ids = &self.symbol_ids;
        let first_id = |name: &str| match positional_names {
            Some(names) => names.iter().position(|n| n == name).map(|i| (i + 1) as u16),
            None => ids.get(name).copied(),
        };
        macro_rules! replace {
            ($field:expr, $name:literal) => {
                $field = first_id($name);
            };
        }
        special_name_ids!(self, replace);
        // The runtime additive path does not set this cache. Constructor
        // prototype installation owns it there, unlike a full rebind.
        self.prototype_key_id = first_id("prototype");
    }

    /// Fill any special-name id cache (`length_id`/`name_id`/… and the RegExp
    /// clusters) that is still `None` from the current realm symbol table
    /// ([`Self::symbol_ids`]). The caches are seeded positionally from the
    /// **top-level** program's names ([`Self::bind_program_symbols`]); an
    /// `eval` / dynamic-`Function` unit that introduces a well-known property
    /// name the outer program never used (e.g. `length` in
    /// `Function('...r', 'return r.length')`) interns it past that range, so the
    /// exotic-property fast paths that gate on `Some(id) == self.length_id`
    /// would otherwise miss it and read the ordinary (absent) own property.
    /// Purely additive — a cache already `Some` is never changed, because the
    /// relinker maps an eval unit's shared name back to the id it already holds
    /// — so this cannot perturb top-level behavior. Called after the eval
    /// bridge relinks a unit's symbols.
    pub(super) fn refresh_special_ids_from_symbols(&mut self) {
        self.refresh_special_ids_matching(None);
    }

    /// [`Self::refresh_special_ids_from_symbols`] for one name only, when
    /// `only` is given. Appending a name to the table can fill no cache but
    /// that name's: every other special name is either in the table already,
    /// with its cache filled when it entered, or still absent from it.
    pub(super) fn refresh_special_ids_matching(&mut self, only: Option<&SymbolName>) {
        let only = match only.map(SymbolName::as_str) {
            // No special name has a lone surrogate.
            Some(None) => return,
            Some(Some(name)) => Some(name),
            None => None,
        };
        let id_of = |ids: &SymbolIds, want: &str| ids.get(want).copied();
        macro_rules! fill {
            ($field:expr, $name:literal) => {
                if $field.is_none() && only.is_none_or(|name| name == $name) {
                    $field = id_of(&self.symbol_ids, $name);
                }
            };
        }
        special_name_ids!(self, fill);
    }

    /// Bind the intrinsic constructors this program references into the
    /// global object, keyed by the program-local symbol id the XS compiler
    /// assigned each name (`names[k]` is the name of id `k + 1`; see
    /// [`crate::symbols`]). Only names that match a known intrinsic are
    /// bound; everything else is left to resolve as an ordinary global (a
    /// `var`/sloppy-global) or to miss. Unmetered: these globals pre-exist
    /// the guest run exactly as XS's do, so no allocation is charged.
    pub fn link_intrinsics(&mut self, names: &[SymbolName]) {
        // The program-symbol name↔id tables and every name-keyed lookup-id
        // cache (`length_id`/`name_id`/… and the RegExp id clusters). Split
        // out because it is derived *purely* from `names` — so
        // [`Self::restore_snapshot_state`] re-derives it identically from the
        // restored `symbol_names` without re-linking intrinsics (the
        // SymbolTables ledger row's restore-time rebuild).
        self.bind_program_symbols(names);
        // OrdinaryToPrimitive reaches these properties implicitly even when
        // the guest never names either one (for example, `String(new
        // Number(3))`). Array's inherited `toString` in turn reaches `join`.
        // They are XS boot default keys, so assigning realm ids here is
        // unmetered. Include them in the full install's input/floor so their
        // intrinsic prototype methods are present from realm creation and a
        // later partial relink cannot resurrect a guest deletion.
        self.intern_static_key("toString");
        self.intern_static_key("valueOf");
        self.intern_static_key("join");
        // Error.prototype.toString reads these implicitly. Materialize their
        // inherited boot data even when source names neither property, so a
        // caught native TypeError does not stringify with the default Error
        // name. Including them in the install floor preserves guest deletions.
        self.intern_static_key("name");
        self.intern_static_key("message");
        // A non-guest-reachable descriptor in the persisted symbol-key table
        // marks the current arguments layout. Unlike a reserved string, this
        // cannot be pre-interned or spoofed by guest JavaScript; no property
        // uses the minted id. Reusing the table avoids a schema-only atom.
        self.intern_symbol_key_reserved(self.template_cache);
        // Every standard global, in its order, before the bindings the
        // program's names select: a global object's own keys do not depend on
        // which of them the program text spells.
        let program_names = self.symbol_names.len();
        self.install_standard_globals();
        let names = self.symbol_names.clone();
        self.install_named_intrinsic_bindings(
            IntrinsicBindingNames::Explicit(&names),
            0,
            true,
            |_| true,
            |id| usize::from(id) <= program_names,
        );
    }

    /// Reify boot-default properties used implicitly by newly linked natives.
    /// Only triggers spelled in this pass count. A dependency may append a
    /// name, so pin the end before interning any of them.
    fn intern_intrinsic_dependencies(
        &mut self,
        names: IntrinsicBindingNames<'_>,
        start: usize,
        end: usize,
    ) {
        let repeated = match names {
            IntrinsicBindingNames::PendingRepeated => {
                repeated_suffix_dependencies(&self.symbol_names[start..end])
            }
            _ => 0,
        };
        let names_group = |vm: &Self, group: DependencyGroup| match names {
            IntrinsicBindingNames::Explicit(names) => group
                .spellings()
                .iter()
                .any(|method| names.iter().any(|name| name.as_str() == Some(method))),
            IntrinsicBindingNames::PendingPositional => group.spellings().iter().any(|method| {
                vm.symbol_ids.get(*method).is_some_and(|&id| {
                    let id = usize::from(id);
                    start < id && id <= end
                })
            }),
            IntrinsicBindingNames::PendingRepeated => repeated & group.bit() != 0,
        };
        // Apply in the established order regardless of the position of an
        // activating spelling in the suffix.
        for group in DependencyGroup::ALL {
            if names_group(self, group) {
                for &key in group.implicit_keys() {
                    self.intern_static_key_unmetered(key);
                }
            }
        }
    }

    /// Install one standard global binding if the current environment admits
    /// it and has not already created or deleted it.
    pub(super) fn install_global_intrinsic_binding(&mut self, name: &SymbolName, id: u16) {
        if self.environment.binding_names.contains(&id) {
            return;
        }
        if self.environment.global_props.contains_key(&id) {
            // Preserve the deletion marker even if a restored fast index was
            // rebuilt independently of the environment's binding history.
            self.environment.binding_names.insert(id);
            return;
        }
        if self.slots.get(self.environment.global_obj).flag & XS_DONT_PATCH_FLAG != 0 {
            return;
        }
        if name != "globalThis"
            && self
                .environment
                .global_names
                .as_ref()
                .is_some_and(|global_names| !global_names.contains(name))
        {
            return;
        }
        if let Some(&func) = name.as_str().and_then(|name| self.intrinsics.get(name)) {
            let func = self.compartment_evaluator(func);
            // The global binding is an own property whose value is a
            // **reference** to the intrinsic function instance, exactly
            // like any other global property (so `get_variable` /
            // `get_this_variable` resolve a `Reference`, and `typeof`
            // sees a callable). Standard intrinsic globals are writable
            // and configurable but non-enumerable. Not metered — a
            // pre-existing global.
            let property =
                self.create_global_property(id, (Kind::Reference, Payload::Reference(func)));
            self.slots.get_mut(property).flag |= XS_DONT_ENUM_FLAG;
        } else if let Some(v) = name.as_str().and_then(value_global) {
            // The primitive value globals `undefined`/`NaN`/`Infinity`
            // (XS's non-writable realm globals): bound as ordinary global
            // properties holding the value, so a reference reads it with
            // no built-in step (pure dispatch, bit-exact against the pin).
            // Their spec descriptor is `{writable:false, enumerable:false,
            // configurable:false}` — carry those flags so a `NaN = x`
            // sloppy assignment is the specified silent no-op and, at
            // declaration instantiation, a `function NaN(){}` fails
            // `CanDeclareGlobalFunction` ([`Self::can_declare_global_function`]).
            let prop = self.create_global_property(id, (v.kind, v.value));
            self.slots.get_mut(prop).flag |=
                XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG;
        } else if name == "globalThis" {
            // The realm's live `globalThis`: an own global property whose
            // value **references the global object itself** (XS's
            // `mxGlobal`, a non-configurable realm global present before
            // the guest runs, so unmetered). Because it is an ordinary
            // global property over `global_obj`, three things follow for
            // free: identifier `globalThis` resolves through the same
            // `global_props` fast index every other global uses; a
            // property read/write on it (`globalThis.x`) walks
            // `global_obj`'s own-property chain — the SAME slots a
            // `var`/sloppy-global declaration materializes and plain
            // identifier resolution sees (kept in lock-step by the
            // `global_obj` arm of `instance_put`/`delete_own_property`);
            // and the intrinsic bindings (`Object`, `Math`, …) are
            // reachable as its properties, since each is itself an own
            // property of `global_obj`. The self-reference
            // (`globalThis.globalThis === globalThis`) is exact — the
            // property's value slot points back at `global_obj`.
            let g = self.environment.global_obj;
            let property =
                self.create_global_property(id, (Kind::Reference, Payload::Reference(g)));
            self.slots.get_mut(property).flag |= XS_DONT_ENUM_FLAG;
        }
    }

    /// Standard globals currently present in the machine name table but not in
    /// this environment's binding history, ordered by stable symbol id.
    ///
    /// This roster is engine-bounded. Do not scan or clone the guest-growing
    /// `symbol_names` table here: computed property operations invoke catch-up,
    /// and a full scan per novel ordinary key would make that path quadratic.
    fn missing_environment_global_bindings(
        &self,
        keep: impl Fn(u16) -> bool,
    ) -> Vec<(u16, SymbolName)> {
        let mut missing: Vec<_> = self
            .intrinsics
            .keys()
            .filter_map(|name| {
                self.symbol_ids
                    .get(*name)
                    .copied()
                    .filter(|id| keep(*id) && !self.environment.binding_names.contains(id))
                    .map(|id| (id, SymbolName::from(*name)))
            })
            .collect();
        for &name in VALUE_GLOBAL_NAMES {
            if let Some(&id) = self.symbol_ids.get(name) {
                if keep(id) && !self.environment.binding_names.contains(&id) {
                    missing.push((id, name.into()));
                }
            }
        }
        missing.sort_unstable_by_key(|(id, _)| *id);
        missing.dedup_by_key(|(id, _)| *id);
        missing
    }

    /// Install the global bindings, prototype methods/data, native value data,
    /// and well-known symbols for the names that `keep` admits — the reusable
    /// body of [`Self::link_intrinsics`] (called
    /// there with `full = true, |_| true`). [`Self::relink_crank`] and the
    /// `eval`/`Function` bridge call it with `full = false` and a filter that
    /// admits only appended ids for the shared intrinsic surface. A separate
    /// per-environment global catch-up handles an older id first linked by a
    /// sibling, without re-installing earlier bindings whose guest monkeypatch
    /// or deletion must win.
    ///
    /// `full` gates the branches that depend on NO program name — the
    /// well-known-symbol installs (`@@toStringTag` tags,
    /// `@@iterator`/`@@asyncIterator` identities, the dispose
    /// aliases): they run unconditionally on every full link, so on a
    /// relink they are always redundant, and the `keep` filter cannot
    /// gate them (symbol-key ids mint top-down from `u16::MAX`, so
    /// every one reads as "appended"). Re-running them on a relink
    /// silently reverted a crank-1 monkeypatch or deletion — and the
    /// Segments branch minted fresh iterator functions per relink
    /// (locked by `relink_preserves_guest_intrinsic_edits`). The
    /// `proto_accessors` branch is name-guarded instead: it installs
    /// when its GUARD name's id passes `keep`, so a later unit that
    /// first references `Intl` still gets the `format` accessor.
    ///
    /// Resolving ids through `symbol_ids` (rather than the positional
    /// `k + 1`) is what lets one body serve the top-level link, the
    /// relink filter, and an eval unit whose names were interned past
    /// the outer program's id range. Requires `bind_program_symbols`
    /// (or the relink) to have populated `symbol_ids` for the full
    /// name set first. Unmetered: these bindings pre-exist any guest
    /// run exactly as XS's realm does.
    pub(super) fn install_intrinsic_bindings(
        &mut self,
        names: &[SymbolName],
        names_start: usize,
        full: bool,
        keep: impl Fn(u16) -> bool,
    ) {
        self.install_named_intrinsic_bindings(
            IntrinsicBindingNames::Explicit(names),
            names_start,
            full,
            &keep,
            &keep,
        );
    }

    /// [`Self::install_intrinsic_bindings`], where `named` admits the ids a
    /// program named rather than those `keep` admits. Naming `Date`, a typed
    /// array, `Intl`, an accessor's owning constructor or an Error installs
    /// that whole surface at once, a convenience for programs that reflect on
    /// it by runtime strings; the link pass interns every standard global's
    /// name for its binding, and that alone must not count as naming them.
    /// Without an explicit list, `names_start` begins the pending suffix and
    /// the current environment has binding history for every existing global.
    fn install_named_intrinsic_bindings(
        &mut self,
        names: IntrinsicBindingNames<'_>,
        names_start: usize,
        full: bool,
        keep: impl Fn(u16) -> bool,
        named: impl Fn(u16) -> bool,
    ) {
        let is_named = |vm: &Self, name: &str| vm.symbol_ids.get(name).is_some_and(|&id| named(id));
        let was_installing = self.installing_intrinsics;
        self.installing_intrinsics = true;
        // Include dependencies in this same installation pass. A later crank
        // can introduce catch/finally without ever spelling their implicit
        // `then` lookup, just as a fresh realm can.
        let before = self.symbol_names.len();
        self.intern_intrinsic_dependencies(names, names_start, before);
        let after = self.symbol_names.len();

        // Dependencies just interned belong to this pass. Names interned
        // further down during surface installation stay above the new floor.
        let exhausted_names;
        let explicit_names = match names {
            IntrinsicBindingNames::Explicit(names) => Some(names),
            IntrinsicBindingNames::PendingRepeated if self.id_space_exhausted => {
                // Expansion can consume the last real ID and enter the
                // legacy placeholder layout before globals are attempted.
                exhausted_names = self.symbol_names[names_start..before].to_vec();
                Some(exhausted_names.as_slice())
            }
            _ => None,
        };
        if let Some(names) = explicit_names {
            self.installed_names_len = names_start + names.len() + (after - before);
            let appended = self.symbol_names[before..after].to_vec();
            for name in names.iter().chain(&appended) {
                if let Some(&id) = self.symbol_ids.get(name) {
                    if keep(id) {
                        self.install_global_intrinsic_binding(name, id);
                    }
                }
            }
        } else {
            self.installed_names_len = after;
            // Ordinary names can neither add a standard binding nor repair
            // its history in an environment whose property index is recorded.
            // Consider only the standard globals, in their original ID order.
            for (id, name) in
                self.missing_environment_global_bindings(|id| keep(id) && usize::from(id) <= after)
            {
                self.install_global_intrinsic_binding(&name, id);
            }
        }
        // The seven ES2025 "new Set methods" reach the ARGUMENT's `has`/`keys`
        // members and (through the returned iterator) `next` via `GetSetRecord`,
        // even when the program never names them textually (e.g.
        // `s1.union(new Set([2,3]))`). Those are XS boot default keys, so
        // force-interning them here — after `bind_program_symbols` populated
        // `symbol_ids` and before the prototype-method binding pass below —
        // makes the gated `Map`/`Set`/array-iterator prototype bindings fire, so
        // a native collection argument resolves `has`/`keys`/`next` through the
        // ordinary prototype chain exactly like a set-like object literal. The
        // names are all boot default keys, so interning charges no metering; the
        // widening fires only for programs that reference a set method, none of
        // which is covered before this change.
        let set_methods_used = DependencyGroup::SetRecord
            .spellings()
            .iter()
            .any(|n| self.symbol_ids.contains_key(*n));
        if set_methods_used {
            for &name in SET_METHOD_KEYS {
                self.intern_static_key(name);
            }
            // The set methods drive a native collection's `keys()`/`values()`
            // iterator from Rust, reading the reused result object's `value`/
            // `done` own properties — which `make_collection_iterator` writes
            // only under the cached `value_id`/`done_id`. When the program never
            // spelled those names, `bind_program_symbols` left the caches `None`,
            // so the result carried no `done` and the driver spun forever. Point
            // the caches at the just-interned ids (a no-op when the program did
            // spell them, so their compiled id already wins).
            if self.value_id.is_none() {
                self.value_id = Some(self.intern_static_key("value"));
            }
            if self.done_id.is_none() {
                self.done_id = Some(self.intern_static_key("done"));
            }
        }
        let iterator_helpers_used = ITERATOR_HELPER_TRIGGERS
            .iter()
            .any(|name| self.symbol_ids.contains_key(*name));
        if iterator_helpers_used {
            for &name in ITERATOR_PROTOCOL_KEYS {
                self.intern_static_key(name);
            }
            if self.value_id.is_none() {
                self.value_id = Some(self.intern_static_key("value"));
            }
            if self.done_id.is_none() {
                self.done_id = Some(self.intern_static_key("done"));
            }
        }
        // `Array.from`, `Object.fromEntries`, `AggregateError`,
        // `Math.sumPrecise` and `Iterator.concat` perform the full iterator
        // protocol even when the guest source never spells `next`, `value`,
        // or `done`. Reify those
        // boot-default names before prototype-method linking so the mandatory
        // observable `Get(iterator, "next")` sees
        // `%ArrayIteratorPrototype%.next` (and can also observe an own
        // override/getter on the returned iterator).
        if ITERATOR_PROTOCOL_TRIGGERS
            .iter()
            .any(|name| self.symbol_ids.contains_key(*name))
        {
            for &name in ITERATOR_PROTOCOL_KEYS {
                self.intern_static_key(name);
            }
            if self.value_id.is_none() {
                self.value_id = Some(self.intern_static_key("value"));
            }
            if self.done_id.is_none() {
                self.done_id = Some(self.intern_static_key("done"));
            }
        }
        // The four collection constructors perform AddEntriesFromIterable (or
        // its Set counterpart) in native code. They therefore read `set` or
        // `add` before acquiring the iterator, then drive `next` and inspect
        // `done`/`value`, even when none of those names occurs in guest source.
        // Reify every implicit boot-default key before the prototype-method
        // linking pass so these operations use the ordinary observable
        // property path and intrinsic iterator-result objects carry fields.
        let collection_constructor_used = COLLECTION_TRIGGERS
            .iter()
            .any(|name| self.symbol_ids.contains_key(*name));
        if collection_constructor_used {
            for &name in COLLECTION_KEYS {
                self.intern_static_key(name);
            }
            if self.value_id.is_none() {
                self.value_id = Some(self.intern_static_key("value"));
            }
            if self.done_id.is_none() {
                self.done_id = Some(self.intern_static_key("done"));
            }
        }
        // `Date.prototype.toJSON` invokes the receiver's `toISOString`
        // property even when the source never names that method directly.
        // Intern it before the prototype-method pass so a Date receiver sees
        // the intrinsic and an ordinary receiver can expose an override.
        if self.symbol_ids.contains_key("toJSON") {
            self.intern_static_key("toISOString");
        }
        // `Map.groupBy` / `Object.groupBy` drive `GetIterator(items)` from Rust,
        // reading the produced result object's `next`/`value`/`done` — even when
        // the program never spells them (e.g. `Map.groupBy([1,2,3], fn)`). Mirror
        // the set-methods widening: force-intern those boot default keys (charges
        // no metering) and point the `value_id`/`done_id` caches at them so the
        // iterator driver reads the reused result object's own properties.
        if self.symbol_ids.contains_key("groupBy") {
            for &name in GROUP_BY_KEYS {
                self.intern_static_key(name);
            }
            if self.value_id.is_none() {
                self.value_id = Some(self.intern_static_key("value"));
            }
            if self.done_id.is_none() {
                self.done_id = Some(self.intern_static_key("done"));
            }
        }
        // `Array.fromAsync` is a native async state machine that drives the
        // iterator protocol (`next`/`value`/`done`/`length`/`return`/`then`)
        // itself, so those atoms and their intrinsic prototype methods must be
        // present even when the guest source never names them. Force-intern
        // them (and seed the id caches) when the program uses `fromAsync`, so
        // the method-linking pass below reifies e.g. `%ArrayIteratorProto%.next`
        // and intrinsic `{value, done}` result objects carry their fields.
        self.ensure_from_async_protocol_atoms();
        // Install the native prototype methods whose names this program
        // references, as own properties of their prototype (unmetered — an
        // inherited intrinsic method, present before the guest runs).
        let typed_array_ctor = self.linked_typed_array_ctor();
        let typed_array_proto =
            typed_array_ctor.and_then(|constructor| self.ctor_prototype.get(&constructor).copied());
        let names_typed_array = TYPED_ARRAY_TYPES.iter().any(|ty| is_named(self, ty.name));
        let date_ctor = self.intrinsics.get("Date").copied();
        let names_date = is_named(self, "Date");
        // Keep the canonical rosters resident while allocations below can
        // unwind. A retry must see the same installer inputs.
        let methods = self.proto_methods.clone();
        for &(proto, mname, mfunc) in &methods {
            // Constructor `prototype` is a mandatory own property even when
            // the program reaches it reflectively through a string key rather
            // than a static `.prototype` access (and therefore has no SYMB
            // atom for the name). It is an XS boot default key, so assigning
            // its program-local id here is unmetered.
            let mid = if mname == "prototype" {
                let pid = self.intern_static_key(mname);
                // The canonical `prototype` key id (a boot default key,
                // present whether or not the program names it statically) —
                // the id `install_own_function_prototype`/`prototype_of` use.
                self.prototype_key_id = Some(pid);
                Some(pid)
            } else if let Some(&id) = self.symbol_ids.get(mname) {
                Some(id)
            } else if proto == self.intl_object && is_named(self, "Intl") {
                // The `Intl.*` constructor and namespace-method properties are
                // reachable reflectively through a string key (e.g.
                // `verifyProperty(Intl, 'NumberFormat', {...})`) with no static
                // `.NumberFormat` access, so the member name carries no SYMB
                // atom. Mirror the `proto_accessors` guard: once the program
                // references `Intl` at all (which already aborts the Intl-less
                // oracle), force-intern the member key **without** metering so
                // `getOwnPropertyDescriptor(Intl, 'NumberFormat')` reveals the
                // real own data property. Non-Intl programs never enter this
                // branch, so their metering is untouched.
                Some(self.intern_static_key_unmetered(mname))
            } else if names_typed_array
                && (Some(proto) == typed_array_ctor || Some(proto) == typed_array_proto)
            {
                // `%TypedArray%` and `%TypedArray%.prototype` are not globals;
                // tests and ordinary programs reach them through the concrete
                // constructor inheritance chain and commonly name their own
                // properties with runtime strings. Materialize the complete
                // shared intrinsic surfaces once any concrete TypedArray is
                // linked, just as the reflective Intl namespace path above
                // does, so `hasOwnProperty` and descriptor operations do not
                // depend on a coincidental static `.from`/`.set` reference.
                Some(self.intern_static_key_unmetered(mname))
            } else if names_date && (Some(proto) == date_ctor || proto == self.date_proto) {
                // Date's constructor and prototype are likewise routinely
                // inspected through runtime strings (`hasOwnProperty`,
                // descriptor helpers, and harness utilities). Once `Date` is
                // linked, expose its complete modeled surface so reflection
                // does not depend on a coincidental static `.UTC`/`.getTime`
                // reference in the same compilation unit.
                Some(self.intern_static_key_unmetered(mname))
            } else {
                None
            };
            if let Some(mid) = mid {
                if !keep(mid) {
                    continue;
                }
                // A property the guest (or an earlier pass) already put
                // there wins — installs are create-only on partial passes
                // so a partial pass cannot clobber a monkeypatch whose
                // name was interned at runtime.
                if !full && self.find_property(proto, mid).is_some() {
                    continue;
                }
                // `%GeneratorFunction.prototype%` and
                // `%AsyncGeneratorFunction.prototype%` carry a configurable,
                // non-writable `prototype` (ECMA-262 27.3.3.2, 27.4.3.2), and
                // those two plus `%AsyncFunction.prototype%` a configurable,
                // non-writable `constructor` (27.3.3.1, 27.4.3.1, 27.7.3.1),
                // matching XS's `fxBuildGenerator` / `fxBuildFunction`
                // (`slot->flag |= XS_DONT_SET_FLAG`).
                let dynamic_function_proto = proto == self.generator_function_proto
                    || proto == self.async_generator_function_proto;
                let flag = if mname == "prototype" && dynamic_function_proto
                    || mname == "constructor"
                        && (dynamic_function_proto || proto == self.async_function_proto)
                {
                    XS_DONT_ENUM_FLAG | XS_DONT_SET_FLAG
                } else if mname == "prototype" {
                    XS_DONT_ENUM_FLAG | XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG
                } else {
                    XS_DONT_ENUM_FLAG
                };
                self.set_own_unmetered_with_flag(
                    proto,
                    mid,
                    Slot::of(Kind::Reference, Payload::Reference(mfunc)),
                    flag,
                );
            }
        }
        // `%GeneratorPrototype%.constructor` and
        // `%AsyncGeneratorPrototype%.constructor` point to `%GeneratorFunction.prototype%`
        // and `%AsyncGeneratorFunction.prototype%` (ES2024 27.5.1.1,
        // 27.6.1.1), not to the dynamic constructors. Each descriptor is
        // non-writable, non-enumerable, and configurable.
        if let Some(cid) = self.constructor_id.filter(|&id| keep(id)) {
            for (proto, function_proto) in [
                (
                    self.async_generator_proto,
                    self.async_generator_function_proto,
                ),
                (self.generator_proto, self.generator_function_proto),
            ] {
                if full
                    || (self.find_property(proto, cid).is_none()
                        && !self.accessors.contains_key(&(proto, cid)))
                {
                    self.set_own_unmetered_with_flag(
                        proto,
                        cid,
                        Slot::of(Kind::Reference, Payload::Reference(function_proto)),
                        XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG,
                    );
                }
            }
        }
        // Inherited prototype data (Error `name`/`message`).
        let data = self.proto_data.clone();
        for (proto, pname, value) in &data {
            if let Some(&pid) = self.symbol_ids.get(*pname) {
                if keep(pid) && (full || self.find_property(*proto, pid).is_none()) {
                    let off = self.alloc_str_text(&value);
                    self.set_own_unmetered_with_flag(
                        *proto,
                        pid,
                        Slot::of(Kind::String, Payload::String(off)),
                        XS_DONT_ENUM_FLAG,
                    );
                }
            }
        }
        // Native prototype accessor properties (`Intl.NumberFormat.prototype`'s
        // `format` getter). Installed as a real ordinary accessor property so
        // `getOwnPropertyDescriptor` reveals `{get, set: undefined,
        // enumerable: false, configurable: true}` and a `.format` read invokes
        // the getter with the receiver as `this`. Bound only when referenced.
        let accessors = self.proto_accessors.clone();
        for &(proto, key, getter, setter, guard) in &accessors {
            if let ProtoAccessorKey::WellKnownSymbol(name) = key {
                if full {
                    if let Some(pid) = self.well_known_symbol_property_id(name) {
                        self.set_own_accessor_unmetered(
                            proto,
                            pid,
                            Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                            setter.map(|function| {
                                Slot::of(Kind::Reference, Payload::Reference(function))
                            }),
                        );
                    }
                }
                continue;
            }
            let ProtoAccessorKey::String(pname) = key else {
                unreachable!()
            };
            // Install only when the owning constructor is referenced (so a
            // non-Intl program's metering is untouched), then force-intern the
            // property key **without** metering — the tests read it by string,
            // so it has no atom id of its own. The GUARD name's id carries the
            // keep gate: a relinked crank or eval unit that first references
            // `Intl` (an appended id) gets the accessor, while one whose
            // earlier link already installed it does not re-install — a guest
            // redefinition of `format` survives.
            let guard_is_kept = if guard == "TypedArray" {
                TYPED_ARRAY_TYPES.iter().any(|ty| is_named(self, ty.name))
            } else {
                is_named(self, guard)
            };
            let property_is_kept = self.symbol_ids.get(pname).copied().is_some_and(&keep);
            if guard_is_kept || property_is_kept {
                let pid = self.intern_static_key_unmetered(pname);
                if !full && self.find_property(proto, pid).is_some() {
                    continue;
                }
                self.set_own_accessor_unmetered(
                    proto,
                    pid,
                    Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                    setter.map(|function| Slot::of(Kind::Reference, Payload::Reference(function))),
                );
            }
        }
        // `Compartment.prototype[Symbol.toStringTag]`, a symbol-keyed DATA
        // property `{value: 'Compartment', writable: false, enumerable: false,
        // configurable: true}` -- `prototype/Symbol.toStringTag.js` reads it
        // with `verifyProperty`, which checks all three attributes and the
        // value, so an accessor or a writable data property both fail it.
        //
        // Installed here rather than in `create_compartment` because the
        // well-known symbol key ids are minted by this pass; `full` gates it
        // for the same reason the `ProtoAccessorKey::WellKnownSymbol` branch
        // above is gated, and `find_property` keeps a guest redefinition from
        // being overwritten by a relink.
        if full && !self.compartment_proto.is_null() {
            if let Some(pid) = self.well_known_symbol_property_id("toStringTag") {
                let proto = self.compartment_proto;
                if self.find_property(proto, pid).is_none()
                    && !self.accessors.contains_key(&(proto, pid))
                {
                    let off = self.alloc_str_text("Compartment");
                    self.set_own_unmetered_with_flag(
                        proto,
                        pid,
                        Slot::of(Kind::String, Payload::String(off)),
                        XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG,
                    );
                }
            }
        }
        // `%Error.prototype%.stack` {get, set} (`XS_DONT_ENUM_FLAG` only —
        // enumerable: false, configurable: true), installed when the program
        // names `Error` so every other program's metering stays untouched;
        // the `stack` key is force-interned unmetered (an XS boot default
        // key, reachable reflectively by string).
        if let Some((proto, getter, setter)) = self.error_stack_accessor {
            let names_error_family = ERROR_STACK_TRIGGERS.iter().any(|n| is_named(self, n));
            // The property id, not a later Error-family constructor name,
            // owns installation. Otherwise introducing RangeError resurrects
            // a stack property the guest deleted in an earlier crank.
            let stack_is_kept = self.symbol_ids.get("stack").copied().is_none_or(&keep);
            if names_error_family && (full || stack_is_kept) {
                let sid = self.intern_static_key_unmetered("stack");
                if full
                    || (self.find_property(proto, sid).is_none()
                        && !self.accessors.contains_key(&(proto, sid)))
                {
                    self.set_own_accessor_unmetered(
                        proto,
                        sid,
                        Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                        Some(Slot::of(Kind::Reference, Payload::Reference(setter))),
                    );
                }
            }
        }
        // Native numeric data properties (`Math.PI` &co.): bound as own
        // properties of their owner under the program-local id, unmetered.
        // Each is a constant: `Math`'s and `Number`'s value properties and
        // every `BYTES_PER_ELEMENT` are { writable: false, enumerable:
        // false, configurable: false } (ECMA-262 21.1.2, 21.3.1, 23.2.6,
        // 23.2.7), as XS builds them.
        let vdata = self.proto_value_data.clone();
        for (owner, pname, value) in &vdata {
            if let Some(&pid) = self.symbol_ids.get(*pname) {
                if keep(pid) && (full || self.find_property(*owner, pid).is_none()) {
                    self.set_own_unmetered_with_flag(
                        *owner,
                        pid,
                        *value,
                        XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG,
                    );
                }
            }
        }
        // Well-known symbols as own properties of the `Symbol` constructor.
        if let Some(&symbol_ctor) = self.intrinsics.get("Symbol") {
            let wks = self.well_known_symbols.clone();
            for (name, value) in &wks {
                if let Some(&wid) = self.symbol_ids.get(*name) {
                    if keep(wid) && (full || self.find_property(symbol_ctor, wid).is_none()) {
                        // Every well-known symbol constant is immutable and
                        // non-enumerable on `%Symbol%` (ECMA-262 20.4.2):
                        // { writable: false, enumerable: false,
                        // configurable: false }.
                        self.set_own_unmetered_with_flag(
                            symbol_ctor,
                            wid,
                            *value,
                            XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG | XS_DONT_DELETE_FLAG,
                        );
                    }
                }
            }
        }
        // The remaining branches depend on NO program name and run on
        // every FULL link; on a relink or eval-bridge install they are
        // redundant re-installs that would revert guest edits (see the
        // fn doc).
        if !full {
            self.installing_intrinsics = was_installing;
            return;
        }
        // `%Symbol.prototype%` and `%Date.prototype%` each have a standard
        // own `@@toPrimitive` method before guest code executes. Materialize
        // the shared key during the initial link so own-symbol enumeration
        // observes both properties even when the source never evaluates
        // `Symbol.toPrimitive` first.
        let _ = self.well_known_symbol_property_id("toPrimitive");
        // Namespace objects and ECMA-402 formatter prototypes carry a
        // `Symbol.toStringTag` string own property (writable:false,
        // enumerable:false, configurable:true — flags `DONT_SET | DONT_ENUM`,
        // but deletable), so `Object.prototype.toString` renders their
        // specified tag and a non-string guest override falls back to the
        // ordinary builtin tag.
        if let Some(tag_id) = self.well_known_symbol_property_id("toStringTag") {
            let typed_array_proto = self
                .linked_typed_array_ctor()
                .and_then(|ctor| self.ctor_prototype.get(&ctor).copied());
            let typed_array_tag_getter = self.link_getter(
                self.intrinsic_link_slots.typed_array_tag_getter,
                NativeMethod::TypedArrayToStringTagGetter,
            );
            if let (Some(proto), Some(getter)) = (typed_array_proto, typed_array_tag_getter) {
                self.set_own_accessor_unmetered(
                    proto,
                    tag_id,
                    Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                    None,
                );
            }
            for (proto, tag) in [
                (self.math_object, "Math"),
                (self.arraybuffer_proto, "ArrayBuffer"),
                (self.list_format_proto, "Intl.ListFormat"),
                (self.plural_rules_proto, "Intl.PluralRules"),
                (self.segmenter_proto, "Intl.Segmenter"),
                (self.date_time_format_proto, "Intl.DateTimeFormat"),
                (self.number_format_proto, "Intl.NumberFormat"),
                (self.segment_iterator_proto, "Segmenter String Iterator"),
                (self.temporal_zoned_proto, "Temporal.ZonedDateTime"),
                (self.temporal_now_object, "Temporal.Now"),
                // `DataView.prototype[Symbol.toStringTag]` is the string
                // "DataView" with the same non-writable/non-enumerable/
                // configurable descriptor.
                (self.dataview_proto, "DataView"),
                (self.promise_proto, "Promise"),
                (self.map_iterator_proto, "Map Iterator"),
                (self.set_iterator_proto, "Set Iterator"),
                (self.regexp_string_iterator_proto, "RegExp String Iterator"),
                // %IteratorHelperPrototype% (ES2025 27.1.2.1.2), the
                // prototype of what `map`, `filter`, `take` and their siblings
                // return.
                (self.iterator_helper_proto, "Iterator Helper"),
                (self.async_generator_proto, "AsyncGenerator"),
                // The generator-family constructor prototypes each carry a
                // `Symbol.toStringTag` string (ES2024 25.2.3.1 / 25.3.3.1 /
                // 27.5.1.5), so `Object.prototype.toString` renders
                // `[object GeneratorFunction]` / `[object Generator]` /
                // `[object AsyncGeneratorFunction]` and a direct symbol read
                // returns the tag — the `%GeneratorPrototype%` /
                // `%GeneratorFunction.prototype%` / `%AsyncGeneratorFunction.prototype%`
                // metadata the intrinsic-metadata corpus pins. Only the
                // `%AsyncGeneratorPrototype%` tag was set before (above); its
                // three siblings were omitted, so every `GeneratorFunction` /
                // `AsyncGeneratorFunction` intrinsic-metadata case diverged from
                // XS on the tag and the toString rendering
                // (endojs/endo-but-for-bots#1046).
                (self.generator_proto, "Generator"),
                (self.generator_function_proto, "GeneratorFunction"),
                (
                    self.async_generator_function_proto,
                    "AsyncGeneratorFunction",
                ),
                // The other tags XS installs (and the ECMA-402 and Temporal
                // ones it lacks the objects for), so `Object.prototype.toString`
                // names a Map, a Symbol wrapper or `JSON` as V8 and XS do
                // rather than `[object Object]`. `%ArrayIteratorPrototype%`
                // still has none: String iterators share it here, where XS
                // tags the two `Array Iterator` and `String Iterator`.
                (self.map_proto, "Map"),
                (self.set_proto, "Set"),
                (self.weakmap_proto, "WeakMap"),
                (self.weakset_proto, "WeakSet"),
                (self.weak_ref_proto, "WeakRef"),
                (self.finalization_registry_proto, "FinalizationRegistry"),
                (
                    self.intrinsic_prototype("SharedArrayBuffer"),
                    "SharedArrayBuffer",
                ),
                (
                    self.intrinsic_prototype("DisposableStack"),
                    "DisposableStack",
                ),
                (
                    self.intrinsic_prototype("AsyncDisposableStack"),
                    "AsyncDisposableStack",
                ),
                (self.async_function_proto, "AsyncFunction"),
                (self.symbol_proto, "Symbol"),
                (self.bigint_proto, "BigInt"),
                (self.intrinsic_object("JSON"), "JSON"),
                (self.intrinsic_object("Reflect"), "Reflect"),
                (self.intrinsic_object("Atomics"), "Atomics"),
                (self.intl_object, "Intl"),
                (self.collator_proto, "Intl.Collator"),
                (self.locale_proto, "Intl.Locale"),
                (self.temporal_object, "Temporal"),
                (self.temporal_instant_proto, "Temporal.Instant"),
                (self.temporal_duration_proto, "Temporal.Duration"),
                (self.temporal_plain_protos[0], "Temporal.PlainDate"),
                (self.temporal_plain_protos[1], "Temporal.PlainTime"),
                (self.temporal_plain_protos[2], "Temporal.PlainDateTime"),
                (self.temporal_plain_protos[3], "Temporal.PlainYearMonth"),
                (self.temporal_plain_protos[4], "Temporal.PlainMonthDay"),
            ] {
                if proto.is_null() {
                    continue;
                }
                let off = self.alloc_str_text(&tag);
                self.set_own_unmetered_with_flag(
                    proto,
                    tag_id,
                    Slot::of(Kind::String, Payload::String(off)),
                    XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG,
                );
            }
        }
        // `%ThrowTypeError%` is frozen (ES2024 10.2.4.1): `length` and `name`
        // become fixed own data properties, and the function is not
        // extensible. Once per machine: a later full link finds it sealed.
        if let Some(thrower) = self.throw_type_error_function() {
            if self.slots.get(thrower).flag & XS_DONT_PATCH_FLAG == 0 {
                let name = self.functions[&thrower].name_chunk;
                for (key, value) in [
                    ("length", Slot::integer(0)),
                    ("name", Slot::of(Kind::String, Payload::String(name))),
                ] {
                    let id = self.intern_static_key_unmetered(key);
                    self.set_own_unmetered_with_flag(
                        thrower,
                        id,
                        value,
                        XS_DONT_ENUM_FLAG | XS_DONT_SET_FLAG | XS_DONT_DELETE_FLAG,
                    );
                }
                self.slots.get_mut(thrower).flag |= XS_DONT_PATCH_FLAG;
            }
        }
        // `Promise[@@species]` is a configurable, non-enumerable accessor
        // whose getter returns its receiver and whose setter is undefined.
        if let (Some(species_id), Some(&promise_ctor)) = (
            self.well_known_symbol_property_id("species"),
            self.intrinsics.get("Promise"),
        ) {
            if let Some(getter) = self.link_getter(
                self.intrinsic_link_slots.promise_species_getter,
                NativeMethod::PromiseSpeciesGetter,
            ) {
                self.set_own_accessor_unmetered(
                    promise_ctor,
                    species_id,
                    Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                    None,
                );
            }
        }
        // `RegExp[@@species]` has the same accessor shape as Promise's but a
        // distinct getter identity.
        if let (Some(species_id), Some(&regexp_ctor)) = (
            self.well_known_symbol_property_id("species"),
            self.intrinsics.get("RegExp"),
        ) {
            if let Some(getter) = self.link_getter(
                self.intrinsic_link_slots.regexp_species_getter,
                NativeMethod::RegExpSpeciesGetter,
            ) {
                self.set_own_accessor_unmetered(
                    regexp_ctor,
                    species_id,
                    Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                    None,
                );
            }
        }
        // `ArrayBuffer[@@species]` has the same accessor shape as Promise's
        // and RegExp's but a distinct getter identity.
        if let (Some(species_id), Some(&array_buffer_ctor)) = (
            self.well_known_symbol_property_id("species"),
            self.intrinsics.get("ArrayBuffer"),
        ) {
            if let Some(getter) = self.link_getter(
                self.intrinsic_link_slots.array_buffer_species_getter,
                NativeMethod::ArrayBufferSpeciesGetter,
            ) {
                self.set_own_accessor_unmetered(
                    array_buffer_ctor,
                    species_id,
                    Some(Slot::of(Kind::Reference, Payload::Reference(getter))),
                    None,
                );
            }
        }
        if let Some(id) = self.well_known_symbol_property_id("asyncIterator") {
            self.set_own_unmetered_with_flag(
                self.instance_prototype(self.async_generator_proto),
                id,
                Slot::of(
                    Kind::Reference,
                    Payload::Reference(self.async_iterator_identity),
                ),
                XS_DONT_ENUM_FLAG,
            );
        }
        // `%IteratorPrototype%[@@dispose]` and
        // `%AsyncIteratorPrototype%[@@asyncDispose]`.
        for (holder, symbol_name, function) in [
            (self.iterator_proto, "dispose", self.iterator_dispose_method),
            (
                self.instance_prototype(self.async_generator_proto),
                "asyncDispose",
                self.async_iterator_dispose_method,
            ),
        ] {
            if let Some(id) = self.well_known_symbol_property_id(symbol_name) {
                self.set_own_unmetered_with_flag(
                    holder,
                    id,
                    Slot::of(Kind::Reference, Payload::Reference(function)),
                    XS_DONT_ENUM_FLAG,
                );
            }
        }
        if let Some(id) = self.well_known_symbol_property_id("iterator") {
            self.set_own_unmetered_with_flag(
                self.iterator_proto,
                id,
                Slot::of(Kind::Reference, Payload::Reference(self.iterator_identity)),
                XS_DONT_ENUM_FLAG,
            );
            // Array.prototype[@@iterator] is the exact same function object as
            // Array.prototype.values. Reuse the boot method identity even when
            // source names only the symbol, so `array[Symbol.iterator]()` and
            // harness-generated iterable wrappers follow ordinary lookup.
            if let Some((_, _, values)) = self
                .proto_methods
                .iter()
                .find(|(holder, name, _)| *holder == self.array_proto && *name == "values")
                .copied()
            {
                self.set_own_unmetered_with_flag(
                    self.array_proto,
                    id,
                    Slot::of(Kind::Reference, Payload::Reference(values)),
                    XS_DONT_ENUM_FLAG,
                );
            }
            // `%TypedArray%.prototype[@@iterator]` is likewise the exact same
            // function object as its `values` method on the shared abstract
            // prototype.
            if let Some(typed_array_proto) = typed_array_proto {
                if let Some((_, _, values)) = self
                    .proto_methods
                    .iter()
                    .find(|(holder, name, _)| *holder == typed_array_proto && *name == "values")
                    .copied()
                {
                    self.set_own_unmetered_with_flag(
                        typed_array_proto,
                        id,
                        Slot::of(Kind::Reference, Payload::Reference(values)),
                        XS_DONT_ENUM_FLAG,
                    );
                }
            }
            self.set_own_unmetered_with_flag(
                self.string_proto,
                id,
                Slot::of(
                    Kind::Reference,
                    Payload::Reference(self.string_iterator_method),
                ),
                XS_DONT_ENUM_FLAG,
            );
            // Map's @@iterator is `entries`; Set's is the shared `values`
            // function. Locate the already-created boot methods directly so
            // the aliases exist even when the source never spells those
            // string keys (a Symbol.iterator-only test).
            for (proto, method_name) in [(self.map_proto, "entries"), (self.set_proto, "values")] {
                if let Some((_, _, function)) = self
                    .proto_methods
                    .iter()
                    .find(|(holder, name, _)| *holder == proto && *name == method_name)
                    .copied()
                {
                    self.set_own_unmetered_with_flag(
                        proto,
                        id,
                        Slot::of(Kind::Reference, Payload::Reference(function)),
                        XS_DONT_ENUM_FLAG,
                    );
                }
            }
            // `%Segments.prototype%[Symbol.iterator]` mints a `%SegmentIterator%`;
            // the iterator itself carries the identity `[Symbol.iterator]`
            // (`%IteratorPrototype%`) so it survives spread/`Array.from`.
            if !self.segments_proto.is_null() {
                self.set_own_unmetered_with_flag(
                    self.segments_proto,
                    id,
                    Slot::of(
                        Kind::Reference,
                        Payload::Reference(self.segments_iterator_method),
                    ),
                    XS_DONT_ENUM_FLAG,
                );
                self.set_own_unmetered_with_flag(
                    self.segment_iterator_proto,
                    id,
                    Slot::of(
                        Kind::Reference,
                        Payload::Reference(self.segment_iterator_identity),
                    ),
                    XS_DONT_ENUM_FLAG,
                );
            }
        }
        // `DisposableStack.prototype[@@dispose]` is the same function as its
        // `dispose`, and likewise `disposeAsync` and `@@asyncDispose`. Take it
        // from the roster rather than the prototype, where `dispose` is
        // installed only once something names it.
        for (native, string_name, symbol_name) in [
            (Native::DisposableStack, "dispose", "dispose"),
            (Native::AsyncDisposableStack, "disposeAsync", "asyncDispose"),
        ] {
            let Some(proto) = self
                .intrinsics
                .get(native.display_name())
                .and_then(|&ctor| self.prototype_of(ctor))
            else {
                continue;
            };
            let Some(function) = self
                .proto_methods
                .iter()
                .find(|(holder, name, _)| *holder == proto && *name == string_name)
                .map(|(_, _, function)| *function)
            else {
                continue;
            };
            let Some(symbol_id) = self.well_known_symbol_property_id(symbol_name) else {
                continue;
            };
            self.set_own_unmetered_with_flag(
                proto,
                symbol_id,
                Slot::of(Kind::Reference, Payload::Reference(function)),
                XS_DONT_ENUM_FLAG,
            );
        }
        self.installing_intrinsics = was_installing;
    }

    /// Intern `name` into the realm's program symbol table as a **program**
    /// symbol (a name a compiled unit references), returning its stable host
    /// id and keeping the forward `symbol_names[id - 1]` entry in step with
    /// the inverse `symbol_ids` [`Self::intern_key`] maintains. A shared name
    /// resolves to the id it already holds; a novel one is appended past the
    /// current range. This is the linkage-ownership primitive the eval bridge
    /// relinks an independently-compiled unit's ids through, so the outer
    /// program and every eval unit share one realm symbol space (rather than
    /// the compiler's per-unit numbering colliding).
    pub(super) fn intern_program_symbol(&mut self, name: impl Into<SymbolName>) -> u16 {
        self.intern_key_reserved(name)
    }

    /// Relink an independently-compiled unit's bytecode into this realm's
    /// symbol space: rewrite every symbol-id operand from the unit's
    /// program-local numbering (indexing `eval_names`, where `eval_names[k]`
    /// is the name of id `k + 1`) to the host realm id the same name holds
    /// here, interning any name the outer program never referenced.
    ///
    /// The walk is `fxReadCode`-exact ([`crate::opcode::instruction_len`]): an
    /// **ID-operand** opcode is precisely one whose `gxCodeSizes` entry is `0`
    /// ([`Opcode::size`] `== 0`), so its 2-byte operand at `pc + 1` is a
    /// symbol id; every other opcode (including the length-prefixed string /
    /// bigint literals whose payloads are data, not code) is skipped by its
    /// own instruction length. Nested function bodies are **inline** after
    /// their `XS_CODE_CODE_*` header (a fixed-size opcode, not a
    /// length-prefixed payload), so this single linear pass rewrites their
    /// ids too. Invalid compiler bytecode returns an invariant halt; key-space
    /// admission raises a catchable RangeError before names are appended.
    pub(super) fn relink_program_symbols(
        &mut self,
        code: &[u8],
        eval_names: &[SymbolName],
    ) -> Result<Vec<u8>, Step> {
        let (site_order, accesses) = Self::template_site_accesses(code)
            .map_err(|_| Step::Host(Halt::EngineInvariant("eval:relink")))?;
        let novel: std::collections::HashSet<_> = eval_names
            .iter()
            .filter(|name| !self.symbol_ids.contains_key(*name))
            .collect();
        self.admit_guest_key_count(novel.len().saturating_add(site_order.len()))?;
        let remapped = (|| {
            let mut out = code.to_vec();
            let mut pc = 0usize;
            while pc < out.len() {
                let op = Opcode::from_u8(out[pc])?;
                let ilen = crate::opcode::instruction_len(&out, pc)?;
                if op.size() == 0 {
                    let id = u16::from_le_bytes([*out.get(pc + 1)?, *out.get(pc + 2)?]);
                    // Id 0 is XS's reserved `XS_NO_ID` (an anonymous function
                    // name, an absent file): it names nothing, so it is left as-is.
                    if id != 0 {
                        // Fail CLOSED on an id beyond the unit's own symbol
                        // atom: `relink_crank` refuses the
                        // same condition as MalformedBytecode; left in
                        // place it would denote whatever realm name holds
                        // that position.
                        let name = eval_names.get((id - 1) as usize)?.clone();
                        let host_id = self.intern_program_symbol(&name);
                        let bytes = host_id.to_le_bytes();
                        out[pc + 1] = bytes[0];
                        out[pc + 2] = bytes[1];
                    }
                }
                pc += ilen;
            }
            Some(out)
        })();
        let mut out = remapped.ok_or(Step::Host(Halt::EngineInvariant("eval:relink")))?;
        match self.apply_template_site_ids(&mut out, site_order, accesses) {
            Ok(()) => Ok(out),
            Err(RelinkError::TableFull) => {
                Err(self.catchable_range_error_msg("property key space exhausted".into()))
            }
            Err(RelinkError::MalformedBytecode) => {
                Err(Step::Host(Halt::EngineInvariant("eval:relink")))
            }
        }
    }

    /// Give every newly compiled tagged-template site a fresh realm key.
    ///
    /// XS's compiler uses a machine-global tag counter, while IronHorse's
    /// independently invoked compiler numbers each unit from `#0`. Ordinary
    /// name relinking would therefore make a later crank/eval alias the first
    /// unit's site. Rewrite only the compiler's hidden cache accesses — the
    /// `GET_PROPERTY` immediately after `TEMPLATE_CACHE` and its paired
    /// `SET_PROPERTY` immediately after `TEMPLATE` — so a user property whose
    /// spelling happens to be `"#0"` keeps its normal string-key identity.
    pub(super) fn template_site_accesses(
        code: &[u8],
    ) -> Result<(Vec<u16>, Vec<(usize, u16)>), RelinkError> {
        let mut site_order = Vec::<u16>::new();
        let mut seen = std::collections::HashSet::<u16>::new();
        let mut accesses = Vec::<(usize, u16)>::new();
        let mut previous = None;
        let mut pc = 0usize;
        while pc < code.len() {
            let op = Opcode::from_u8(code[pc]).ok_or(RelinkError::MalformedBytecode)?;
            let ilen =
                crate::opcode::instruction_len(code, pc).ok_or(RelinkError::MalformedBytecode)?;
            let cache_get = previous == Some(Opcode::XS_CODE_TEMPLATE_CACHE)
                && op == Opcode::XS_CODE_GET_PROPERTY;
            let cache_set =
                previous == Some(Opcode::XS_CODE_TEMPLATE) && op == Opcode::XS_CODE_SET_PROPERTY;
            if cache_get || cache_set {
                let a = *code.get(pc + 1).ok_or(RelinkError::MalformedBytecode)?;
                let b = *code.get(pc + 2).ok_or(RelinkError::MalformedBytecode)?;
                let old = u16::from_le_bytes([a, b]);
                if cache_get && seen.insert(old) {
                    site_order.push(old);
                }
                if cache_set && !seen.contains(&old) {
                    return Err(RelinkError::MalformedBytecode);
                }
                accesses.push((pc, old));
            }
            previous = Some(op);
            pc += ilen;
        }

        Ok((site_order, accesses))
    }

    pub(super) fn apply_template_site_ids(
        &mut self,
        code: &mut [u8],
        site_order: Vec<u16>,
        accesses: Vec<(usize, u16)>,
    ) -> Result<(), RelinkError> {
        if self.symbol_names.len().saturating_add(site_order.len())
            >= self.next_symbol_key_id as usize
        {
            return Err(RelinkError::TableFull);
        }
        let mut sites = std::collections::HashMap::<u16, u16>::new();
        for old in site_order {
            // NUL keeps this internal name visually distinct in diagnostics.
            // Absence is checked so even an adversarial earlier runtime
            // string cannot make two sites share an id.
            let mut nonce = self.symbol_names.len();
            let name = loop {
                let candidate = format!("\0ironhorse-template-site:{nonce}");
                if !self.symbol_ids.contains_key(&candidate) {
                    break candidate;
                }
                nonce = nonce.checked_add(1).ok_or(RelinkError::TableFull)?;
            };
            sites.insert(old, self.append_name_key(&name));
        }
        for (pc, old) in accesses {
            let fresh = *sites.get(&old).ok_or(RelinkError::MalformedBytecode)?;
            let bytes = fresh.to_le_bytes();
            code[pc + 1] = bytes[0];
            code[pc + 2] = bytes[1];
        }
        Ok(())
    }

    /// Relink a later crank COMPILED AGAINST ITS OWN symbol table onto
    /// this machine's persisted table (side-table ledger G2: the
    /// per-crank relinking lift). Program-symbol ids are 1-based table
    /// positions, so a crank whose compiled table differs from the
    /// machine's would silently bind the wrong globals and properties;
    /// before this, such a crank was refused outright. Relinking makes
    /// it run correctly instead: each crank name resolves to its
    /// existing machine id or extends the table (append-only — every
    /// id already stored in heap slot records keeps its meaning), and
    /// every ID operand in the bytecode is rewritten through that map
    /// ([`crate::opcode::remap_ids`]; nested function bodies included).
    /// On extension the derived caches have the same IDs as at boot.
    ///
    /// Appended names and fresh tagged-template sites must fit below the
    /// symbol-key range with the engine reserve intact. Existing string
    /// keys already occupy entries in the forward table. During remapping
    /// the instruction walker refuses undecodable code or IDs outside the
    /// artifact's own name table.
    pub fn relink_crank(
        &mut self,
        bytecode: &[u8],
        crank_names: &[SymbolName],
    ) -> Result<Vec<u8>, RelinkError> {
        self.relink_crank_tracking_changes(bytecode, crank_names, &mut false)
    }

    /// Find first positions from the authoritative table when the inverse
    /// may contain old rebind entries or exhaustion placeholders, or the
    /// forward table contains duplicate spellings. Store only names the
    /// artifact asks for. A length mismatch rules out a byte-level lookup.
    pub(crate) fn first_relink_ids<'a>(
        stored_names: &[SymbolName],
        crank_names: &'a [SymbolName],
    ) -> std::collections::HashMap<&'a SymbolName, Option<u16>> {
        let mut ids: std::collections::HashMap<_, _> =
            crank_names.iter().map(|name| (name, None)).collect();
        let mut missing = ids.len();
        if missing == 0 {
            return ids;
        }
        let lengths: std::collections::HashSet<_> =
            ids.keys().map(|name| name.as_bytes().len()).collect();
        for (position, stored) in stored_names.iter().enumerate() {
            #[cfg(all(test, feature = "deterministic-math"))]
            RELINK_WORK.with_borrow_mut(|work| work.historical_probes += 1);
            let len = stored.as_bytes().len();
            if !lengths.contains(&len) {
                continue;
            }
            #[cfg(all(test, feature = "deterministic-math"))]
            RELINK_WORK.with_borrow_mut(|work| work.historical_hash_bytes += len);
            if let Some(id @ None) = ids.get_mut(stored) {
                *id = Some((position + 1) as u16);
                missing -= 1;
                if missing == 0 {
                    break;
                }
            }
        }
        ids
    }

    // Mark before operations that can change the realm, even if they later
    // refuse. The delivery owner can keep a prefix only for earlier errors.
    pub(super) fn relink_crank_tracking_changes(
        &mut self,
        bytecode: &[u8],
        crank_names: &[SymbolName],
        may_have_changed: &mut bool,
    ) -> Result<Vec<u8>, RelinkError> {
        if self.shared_compartments {
            *may_have_changed = true;
            for name in crank_names {
                if let Some(id) = self.symbol_ids.get(name).copied() {
                    self.consider_shared_binding(id, name);
                }
            }
        }

        let old_len = self.symbol_names.len();
        let positional = self.symbol_ids.is_positional() && !self.id_space_exhausted;
        let append_positionally = !self.shared_compartments && old_len != 0 && positional;

        let (site_order, accesses) = Self::template_site_accesses(bytecode)?;
        if crank_names == self.symbol_names.as_slice() {
            let mut remapped = bytecode.to_vec();
            if !self.has_guest_key_capacity(site_order.len()) {
                return Err(RelinkError::TableFull);
            }
            *may_have_changed = true;
            self.apply_template_site_ids(&mut remapped, site_order, accesses)?;
            self.prepare_pending_intrinsic_keys();
            return Ok(remapped);
        }
        let first_positions =
            (!positional).then(|| Self::first_relink_ids(&self.symbol_names, crank_names));
        let mut novel_names = Vec::new();
        let mut novel_ids = std::collections::HashMap::new();
        let mut map: Vec<u16> = Vec::with_capacity(crank_names.len());
        for name in crank_names {
            #[cfg(all(test, feature = "deterministic-math"))]
            RELINK_WORK.with_borrow_mut(|work| work.artifact_lookups += 1);
            let existing = if let Some(first_positions) = &first_positions {
                first_positions.get(name).copied().flatten()
            } else {
                self.symbol_ids.get(name).copied()
            };
            let id = match existing.or_else(|| novel_ids.get(name).copied()) {
                Some(id) => id,
                None => {
                    let next = old_len + novel_names.len() + 1;
                    if next.saturating_add(PROPERTY_KEY_RESERVE) >= self.next_symbol_key_id as usize
                    {
                        return Err(RelinkError::TableFull);
                    }
                    let id = next as u16;
                    novel_names.push(name);
                    novel_ids.insert(name, id);
                    id
                }
            };
            map.push(id);
        }
        // Growing the table cannot alias any interned id: string keys
        // live IN the table (appended at intern time, so a crank name
        // equal to a runtime-minted name resolves to the minted id — the
        // aliasing-free outcome), and symbol-key ids are allocated
        // top-down from `u16::MAX`, far above any table position until
        // the spaces meet — which the `TableFull` bound above refuses.
        // The old shared-counter design had to refuse extension whenever
        // a runtime-interned id was STORED; the split id space retires
        // that refusal entirely.
        let mut remapped = crate::opcode::remap_ids(bytecode, |id| {
            if id == 0 {
                // XS_NO_ID: the "no name" sentinel, never a table
                // position.
                return Some(0);
            }
            map.get(id as usize - 1).copied()
        })
        .ok_or(RelinkError::MalformedBytecode)?;
        if !self.has_guest_key_capacity(novel_names.len().saturating_add(site_order.len())) {
            return Err(RelinkError::TableFull);
        }
        *may_have_changed = true;
        if !novel_names.is_empty() {
            #[cfg(all(test, feature = "deterministic-math"))]
            RELINK_WORK.with_borrow_mut(|work| work.novel_appends += novel_names.len());
            if append_positionally {
                // Each name has passed admission and occurs once in this
                // suffix. Its next positional id agrees with the remap.
                self.environment.globals_caught_up_at = None;
                for name in novel_names {
                    self.append_name_key(name);
                }
                // Repair every cached id, including stale Some entries,
                // exactly as the historical full bind would.
                self.rebind_special_ids(None);
            } else {
                let mut extended = self.symbol_names.clone();
                #[cfg(all(test, feature = "deterministic-math"))]
                RELINK_WORK.with_borrow_mut(|work| {
                    work.historical_copies += extended.len();
                    work.full_rebinds += 1;
                });
                extended.extend(novel_names.into_iter().cloned());
                if old_len == 0 {
                    // Initial relinking must establish the implicit keys and
                    // current-layout marker, or restore mistakes this current
                    // machine for a legacy layout and changes allocation order.
                    self.link_intrinsics(&extended);
                    if self.id_space_exhausted {
                        return Err(RelinkError::TableFull);
                    }
                } else {
                    // This reconstruction preserves the entire certified prefix
                    // and appends only novel spellings. The generic binder cannot
                    // assume that relationship for its other callers.
                    let prepared = self.intrinsic_link_slots.prepared_iterator_surface;
                    self.bind_program_symbols(&extended);
                    self.intrinsic_link_slots.prepared_iterator_surface = prepared;
                }
            }
        }
        self.apply_template_site_ids(&mut remapped, site_order, accesses)?;
        self.prepare_pending_intrinsic_keys();
        Ok(remapped)
    }

    /// `%ThrowTypeError%`: the getter boot recorded for
    /// `%Function.prototype%.caller`.
    pub(super) fn throw_type_error_function(&self) -> Option<crate::value::SlotIndex> {
        self.proto_accessors
            .iter()
            .find(|(holder, key, ..)| {
                *holder == self.function_proto && *key == ProtoAccessorKey::String("caller")
            })
            .map(|&(_, _, getter, ..)| getter)
    }

    /// The boot intrinsic named `name` (a namespace object such as `JSON`),
    /// or [`crate::value::SlotIndex::NULL`] in a profile without it.
    fn intrinsic_object(&self, name: &str) -> crate::value::SlotIndex {
        self.intrinsics
            .get(name)
            .copied()
            .unwrap_or(crate::value::SlotIndex::NULL)
    }

    /// The `prototype` of the boot constructor named `name`, or
    /// [`crate::value::SlotIndex::NULL`] in a profile without it.
    pub(super) fn intrinsic_prototype(&self, name: &str) -> crate::value::SlotIndex {
        self.intrinsics
            .get(name)
            .and_then(|ctor| self.ctor_prototype.get(ctor))
            .copied()
            .unwrap_or(crate::value::SlotIndex::NULL)
    }

    fn can_prepare_iterator_surface(&self) -> bool {
        self.realm.intrinsics().is_locked_down()
            && !self.shared_compartments
            && self.environment.global_names.is_none()
            && !self.environment.may_have_unrecorded_global_properties
            && !self.installing_intrinsics
            && !self.id_space_exhausted
            && self.symbol_ids.is_positional()
            && self.installed_names_len <= self.symbol_names.len()
            && self.symbol_names.len() < usize::from(self.next_symbol_key_id)
    }

    fn iterator_surface_rosters(&self) -> [usize; 7] {
        [
            self.intrinsics.len(),
            self.proto_methods.len(),
            self.proto_data.len(),
            self.proto_value_data.len(),
            self.proto_accessors.len(),
            self.well_known_symbols.len(),
            usize::from(self.error_stack_accessor.is_some()),
        ]
    }

    fn iterator_surface_cached_ids(&self) -> [Option<u16>; 6] {
        [
            self.prototype_key_id,
            self.value_id,
            self.done_id,
            self.length_id,
            self.then_id,
            self.constructor_id,
        ]
    }

    pub(super) fn invalidate_prepared_iterator_surface(&mut self) {
        self.intrinsic_link_slots.prepared_iterator_surface = None;
    }

    /// Derive a certificate at successful standalone lockdown or after all
    /// restore rows and migrations are complete. The certificate only covers
    /// name positions and installer side effects. It says nothing about the
    /// current value, descriptor or presence of an iterator method.
    pub(super) fn derive_prepared_iterator_surface(&mut self) {
        self.invalidate_prepared_iterator_surface();
        if !self.can_prepare_iterator_surface() {
            return;
        }
        let floor = self.installed_names_len;
        let covered = |name: &str| {
            self.symbol_ids
                .get(name)
                .copied()
                .filter(|id| usize::from(*id) <= floor)
        };
        let cached_ids = self.iterator_surface_cached_ids();
        for (name, cached) in [
            "prototype",
            "value",
            "done",
            "length",
            "then",
            "constructor",
        ]
        .into_iter()
        .zip(cached_ids)
        {
            if cached.is_none() || covered(name) != cached {
                return;
            }
        }

        let fixed = [
            SET_METHOD_KEYS,
            ITERATOR_HELPER_TRIGGERS,
            ITERATOR_PROTOCOL_KEYS,
            ITERATOR_PROTOCOL_TRIGGERS,
            COLLECTION_TRIGGERS,
            COLLECTION_KEYS,
            GROUP_BY_KEYS,
            FROM_ASYNC_KEYS,
            ERROR_STACK_TRIGGERS,
            &[
                FROM_ASYNC_TRIGGER,
                "Intl",
                "Date",
                "Symbol",
                "groupBy",
                "toJSON",
                "toISOString",
            ],
        ];
        let names =
            fixed
                .into_iter()
                .flatten()
                .copied()
                .chain(DependencyGroup::ALL.into_iter().flat_map(|group| {
                    group
                        .spellings()
                        .iter()
                        .chain(group.implicit_keys())
                        .copied()
                }));
        let names = names
            .chain(TYPED_ARRAY_TYPES.iter().map(|ty| ty.name))
            .chain(self.proto_methods.iter().map(|(_, name, _)| *name))
            .chain(self.proto_data.iter().map(|(_, name, _)| *name))
            .chain(self.proto_value_data.iter().map(|(_, name, _)| *name))
            .chain(self.well_known_symbols.iter().map(|(name, _)| *name));
        if !names.into_iter().all(|name| covered(name).is_some()) {
            return;
        }
        for (_, key, _, _, guard) in &self.proto_accessors {
            if let ProtoAccessorKey::String(name) = key {
                // TypedArray's pseudo-guard uses the concrete constructors
                // checked above. Well-known-symbol accessors are full-only.
                if covered(name).is_none() || (*guard != "TypedArray" && covered(guard).is_none()) {
                    return;
                }
            }
        }
        if !self
            .intrinsics
            .keys()
            .copied()
            .chain(VALUE_GLOBAL_NAMES.iter().copied())
            .all(|name| {
                covered(name).is_some_and(|id| self.environment.binding_names.contains(&id))
            })
        {
            return;
        }
        self.intrinsic_link_slots.prepared_iterator_surface = Some(PreparedIteratorSurface {
            floor,
            global: self.environment.global_obj,
            rosters: self.iterator_surface_rosters(),
            cached_ids,
        });
    }

    /// Bring the intrinsic name floor and the current global up to date.
    /// Recheck the live prerequisites after guest reentry or key coercion.
    /// With the certificate, new positional names need no installer work.
    /// The caller still performs the ordinary property operation.
    pub(super) fn prepare_pending_intrinsic_keys(&mut self) {
        let sizes = self.intrinsic_global_catch_up_sizes();
        if self.installed_names_len == sizes.0
            && self.environment.globals_caught_up_at == Some(sizes)
        {
            return;
        }

        let prepared = self.intrinsic_link_slots.prepared_iterator_surface;
        if prepared.is_some_and(|proof| {
            self.can_prepare_iterator_surface()
                && proof.floor <= self.installed_names_len
                && proof.global == self.environment.global_obj
                && proof.rosters == self.iterator_surface_rosters()
                && proof.cached_ids == self.iterator_surface_cached_ids()
        }) {
            self.installed_names_len = sizes.0;
            self.environment.globals_caught_up_at = Some(sizes);
        } else {
            self.install_pending_intrinsics();
        }
    }

    fn intrinsic_global_catch_up_sizes(&self) -> (usize, usize, usize) {
        (
            self.symbol_names.len(),
            self.environment.binding_names.len(),
            self.intrinsics.len(),
        )
    }

    /// Install the machine-wide intrinsic-surface suffix and then catch the
    /// current environment up on standard globals. Prototype surfaces are
    /// shared across compartments, so `installed_names_len` remains their
    /// create-only high-water. Globals are per environment: `binding_names`
    /// records bindings that environment created (including later deletions),
    /// so a sibling advancing the machine floor cannot suppress a missing
    /// global here. Run on every relink, aligned or not.
    pub(super) fn install_pending_intrinsics(&mut self) {
        if self.symbol_names.len() > self.installed_names_len {
            let floor = self.installed_names_len;
            let installing = self.installing_intrinsics;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let keep = |id| usize::from(id) > floor;
                // An imported global index may carry unrecorded ordinary
                // globals that the standard roster cannot discover.
                if self.environment.may_have_unrecorded_global_properties || self.id_space_exhausted
                {
                    let names = self.symbol_names[floor..].to_vec();
                    self.install_intrinsic_bindings(&names, floor, false, keep);
                } else {
                    let names = if self.symbol_ids.is_positional() {
                        IntrinsicBindingNames::PendingPositional
                    } else {
                        IntrinsicBindingNames::PendingRepeated
                    };
                    self.install_named_intrinsic_bindings(names, floor, false, keep, keep);
                }
            }));
            if let Err(payload) = result {
                // A host ceiling can abort a create-only pass. Leave the
                // suffix pending so retrying after the host raises the ceiling
                // completes any property whose allocation did not commit.
                self.installed_names_len = floor;
                self.installing_intrinsics = installing;
                std::panic::resume_unwind(payload);
            }
        }

        let sizes = self.intrinsic_global_catch_up_sizes();
        if self.environment.globals_caught_up_at == Some(sizes) {
            return;
        }
        let missing = self.missing_environment_global_bindings(|_| true);
        if missing.is_empty() {
            self.environment.globals_caught_up_at = Some(sizes);
            return;
        }
        self.environment.globals_caught_up_at = None;
        let installing = self.installing_intrinsics;
        self.installing_intrinsics = true;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for (id, name) in &missing {
                self.install_global_intrinsic_binding(name, *id);
            }
        }));
        self.installing_intrinsics = installing;
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    /// Every object the boot rosters give lazily installed members, but the
    /// global object, whose standard bindings link installs all at once
    /// ([`Self::install_standard_globals`]): the initial
    /// [`Self::pending_surfaces`].
    pub(super) fn intrinsic_surface_holders(
        &self,
    ) -> std::collections::HashSet<crate::value::SlotIndex> {
        let mut holders: std::collections::HashSet<_> = self
            .proto_methods
            .iter()
            .map(|(owner, _, _)| *owner)
            .chain(self.proto_data.iter().map(|(owner, _, _)| *owner))
            .chain(self.proto_value_data.iter().map(|(owner, _, _)| *owner))
            .chain(
                self.proto_accessors
                    .iter()
                    .map(|(owner, _, _, _, _)| *owner),
            )
            .chain(self.intrinsics.get("Symbol").copied())
            .chain(self.error_stack_accessor.map(|(owner, _, _)| owner))
            .collect();
        holders.remove(&self.environment.global_obj);
        holders
    }

    /// Ensure `inst` exposes every modeled string-named own intrinsic before
    /// `[[OwnPropertyKeys]]` observes it. A constructor reached through a
    /// runtime-computed global name can exist before any of its member names
    /// entered the program symbol table. Direct property access installs one
    /// requested name, but own-key reflection must reveal the whole surface.
    ///
    /// Existing ids are only collected, never reinstalled: the machine-wide
    /// intrinsic-surface floor and the current environment's binding history
    /// leave guest deletions and replacements alone. Newly interned names
    /// describe boot properties that have never been observable in this
    /// machine, so their create-only installation is sound and unmetered.
    /// Each lands at its place in the object's key order
    /// ([`Self::place_intrinsic_key`]), so what was reflected on first, or
    /// interned when, does not show.
    pub(super) fn materialize_intrinsic_own_surface(&mut self, inst: crate::value::SlotIndex) {
        // Whether `inst` is still in `pending_surfaces` must not decide what
        // this does: the set is derived at boot and not persisted, so a
        // resumed machine would install, and charge, where its live twin did
        // not.
        // Materialization is boot work, never authority to extend a sealed object.
        if self.slots.get(inst).flag & XS_DONT_PATCH_FLAG != 0 {
            return;
        }
        let mut member_names: Vec<&'static str> = self
            .proto_methods
            .iter()
            .filter_map(|(owner, name, _)| (*owner == inst).then_some(*name))
            .chain(
                self.proto_data
                    .iter()
                    .filter_map(|(owner, name, _)| (*owner == inst).then_some(*name)),
            )
            .chain(
                self.proto_value_data
                    .iter()
                    .filter_map(|(owner, name, _)| (*owner == inst).then_some(*name)),
            )
            .chain(
                self.proto_accessors
                    .iter()
                    .filter_map(|(owner, key, _, _, _)| match key {
                        ProtoAccessorKey::String(name) if *owner == inst => Some(*name),
                        _ => None,
                    }),
            )
            .collect();
        if self.intrinsics.get("Symbol").copied() == Some(inst) {
            member_names.extend(self.well_known_symbols.iter().map(|(name, _)| *name));
        }
        if self
            .error_stack_accessor
            .is_some_and(|(owner, _, _)| owner == inst)
        {
            member_names.push("stack");
        }
        // Installed beside the roster, once `constructor` is a name
        // ([`Self::install_intrinsic_bindings`]).
        if inst == self.async_generator_proto {
            member_names.push("constructor");
        }
        // The global object's standard bindings are all installed at link
        // ([`Self::install_standard_globals`]), but reflecting on it still
        // completes the pending suffix, as it does for an intrinsic.
        if member_names.is_empty() && inst != self.environment.global_obj {
            return;
        }
        // Complete symbol-keyed boot surfaces before own-key reflection or
        // integrity operations. Interning once also preserves later deletions.
        let descriptors: Vec<_> = self
            .well_known_symbols
            .iter()
            .filter_map(|(_, value)| {
                if let Payload::Reference(descriptor) = value.value {
                    Some(descriptor)
                } else {
                    None
                }
            })
            .collect();
        for descriptor in descriptors {
            self.intern_symbol_key_reserved(descriptor);
        }
        member_names.sort_unstable();
        member_names.dedup();
        for name in member_names {
            self.intern_static_key_unmetered(name);
        }
        self.install_pending_intrinsics();
        self.pending_surfaces.remove(&inst);
    }

    /// Materialize a standard global when its name first enters the runtime
    /// key table through reflection rather than an identifier atom. Intrinsic
    /// global properties pre-exist guest execution in ECMAScript, so this is
    /// unmetered and carries the standard writable/non-enumerable/configurable
    /// data-property shape. The caller invokes this only for a newly interned
    /// name: once a guest deletes the property, the existing key prevents a
    /// later lookup from resurrecting it. The name and property (or its
    /// deletion) then travel through the ordinary snapshot tables.
    pub(super) fn materialize_runtime_global(&mut self, id: u16, name: &str) {
        if name != "globalThis"
            && self
                .environment
                .global_names
                .as_ref()
                .is_some_and(|global_names| !global_names.contains(&SymbolName::from(name)))
        {
            return;
        }
        if self.environment.global_obj.is_null()
            || self.environment.global_props.contains_key(&id)
            || self.slots.get(self.environment.global_obj).flag & XS_DONT_PATCH_FLAG != 0
        {
            return;
        }
        let value = if let Some(function) = self.intrinsics.get(name).copied() {
            Some(Slot::of(
                Kind::Reference,
                Payload::Reference(self.compartment_evaluator(function)),
            ))
        } else if let Some(value) = value_global(name) {
            Some(value)
        } else if name == "globalThis" {
            Some(Slot::of(
                Kind::Reference,
                Payload::Reference(self.environment.global_obj),
            ))
        } else {
            None
        };
        let Some(value) = value else { return };
        let property = self.create_global_property(id, (value.kind, value.value));
        if value_global(name).is_some() {
            self.slots.get_mut(property).flag |=
                XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG | XS_DONT_ENUM_FLAG;
        } else {
            self.slots.get_mut(property).flag |= XS_DONT_ENUM_FLAG;
        }
    }
}
