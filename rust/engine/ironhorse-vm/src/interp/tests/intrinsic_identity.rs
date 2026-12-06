use super::*;
use crate::SlotIndex;

fn full_link_names() -> Vec<SymbolName> {
    let (_, symbols) = ironhorse_compile::compile_atoms("[][Symbol.iterator]();").unwrap();
    crate::parse_symbols(&symbols)
}

fn stage_closures(count: usize) -> Interp {
    // All workloads compile the same names and retain the closures on a
    // distinct global, away from the Array used by the guard.
    let (code, symbols) = ironhorse_compile::compile_atoms(&format!(
        "var retained = []; for (var i = 0; i < {count}; i++) {{
            let captured = i; retained[i] = () => captured;
        }} 0;",
    ))
    .unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&crate::parse_symbols(&symbols));
    let outcome = vm.run(&code);
    assert!(outcome.completed, "{:?}", outcome.halt);
    assert_eq!(vm.function_state_snapshot().functions.len(), count);
    vm
}

#[test]
fn intrinsic_identity_lookup_requests_bound_full_and_sparse_pending_paths() {
    for count in [0, 32, 512] {
        let mut full = stage_closures(count);
        let names = full.program_symbol_names().to_vec();
        full.intrinsic_link_slots.lookup_requests.set(0);
        full.install_intrinsic_bindings(&names, 0, true, |_| false);
        assert_eq!(full.intrinsic_link_slots.lookup_requests.get(), 6);

        for (key, positional) in [
            ("unrelatedPending", false),
            ("unrelatedPending", true),
            ("Uint8Array", false),
            ("Uint8Array", true),
        ] {
            let mut vm = stage_closures(count);
            let array = vm.new_array();
            if key != "Uint8Array" {
                let (code, symbols) =
                    ironhorse_compile::compile_atoms(r#"JSON.parse('{"unrelatedPending":0}'); 0"#)
                        .unwrap();
                let code = vm
                    .relink_crank(&code, &crate::parse_symbols(&symbols))
                    .unwrap();
                assert!(vm.run(&code).completed);
            }
            if positional || key == "Uint8Array" {
                let mut names = vm.program_symbol_names().to_vec();
                if positional {
                    names.push(key.into());
                }
                // The standard global spelling exists at boot. An admitted
                // earlier floor makes its canonical occurrence pending.
                let floor = if key == "Uint8Array" {
                    usize::from(*vm.symbol_ids.get(key).unwrap()) - 1
                } else {
                    vm.installed_names_len
                };
                let slots = std::mem::take(&mut vm.slots);
                let chunks = std::mem::take(&mut vm.chunks);
                let meter = vm.meter_state();
                vm.restore_snapshot_state(slots, chunks, vec![], names, meter)
                    .unwrap();
                assert!(vm.restore_installed_names_floor(floor.try_into().unwrap()));
                assert_eq!(vm.symbol_ids.is_positional(), !positional);
            }

            assert!(!vm.symbol_ids.contains_key("values"));
            vm.intrinsic_link_slots.lookup_requests.set(0);
            assert!(
                vm.array_iterates_intrinsically(array)
                    .expect("iterator check")
            );
            assert_eq!(
                vm.intrinsic_link_slots.lookup_requests.get(),
                1,
                "count={count}, key={key}, positional={positional}"
            );
            if key == "Uint8Array" {
                let ctor = vm.intrinsic_link_slots.typed_array_ctor;
                let proto = vm.ctor_prototype[&ctor];
                let values = *vm.symbol_ids.get("values").unwrap();
                assert!(vm.ordinary_get_own_descriptor(proto, values).is_some());
                // Shared surface installation itself can leave new names
                // pending. Drain those before checking the empty suffix.
                vm.install_pending_intrinsics();
            }
            vm.intrinsic_link_slots.lookup_requests.set(0);
            assert!(
                vm.array_iterates_intrinsically(array)
                    .expect("iterator check")
            );
            // A guard with no pending suffix requests no additional
            // canonical metadata.
            assert_eq!(vm.intrinsic_link_slots.lookup_requests.get(), 0);
        }
    }
}

fn reference(slot: SlotIndex) -> Slot {
    Slot::of(Kind::Reference, Payload::Reference(slot))
}

fn assert_aliases(vm: &mut Interp, typed_proto: SlotIndex) {
    let iterator = vm.well_known_symbol_property_id("iterator").unwrap();
    for owner in [vm.array_proto, typed_proto] {
        let (_, _, function) = vm
            .proto_methods
            .iter()
            .find(|&&(holder, name, _)| holder == owner && name == "values")
            .copied()
            .unwrap();
        let alias = vm.ordinary_get_own_descriptor(owner, iterator).unwrap();
        assert_eq!(alias.value, Some(reference(function)));
        assert_eq!(alias.writable, Some(true));
        assert_eq!(alias.enumerable, Some(false));
        assert_eq!(alias.configurable, Some(true));
    }
}

#[test]
fn intrinsic_identity_boot_tags_are_unique_and_have_a_live_relation() {
    let mut vm = Interp::new();
    let fingerprint: String = vm
        .derive_boot_fingerprint()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let baseline = if cfg!(feature = "deterministic-math") {
        "de10f33761556b61c53244cc1f1c3de8cab4dc4c19cf637b60a3dfdcd31b92ac"
    } else {
        "a3767a539cab074824267dfb5cd6f1d257cb533a5b7eec69749ffe58624a9c3f"
    };
    assert_eq!(fingerprint, baseline);
    let fixed = &vm.intrinsic_link_slots;
    let ctor = fixed.typed_array_ctor;
    let proto = vm.ctor_prototype[&ctor];
    let constructor_matches: Vec<_> = vm
        .functions
        .iter()
        .filter(|(_, info)| info.native == Some(Native::TypedArrayBase))
        .map(|(&slot, _)| slot)
        .collect();
    assert_eq!(constructor_matches, [ctor]);
    for (tag, expected) in [
        (
            NativeMethod::TypedArrayToStringTagGetter,
            fixed.typed_array_tag_getter,
        ),
        (
            NativeMethod::PromiseSpeciesGetter,
            fixed.promise_species_getter,
        ),
        (
            NativeMethod::RegExpSpeciesGetter,
            fixed.regexp_species_getter,
        ),
        (
            NativeMethod::ArrayBufferSpeciesGetter,
            fixed.array_buffer_species_getter,
        ),
    ] {
        let matches: Vec<_> = vm
            .functions
            .iter()
            .filter(|(_, info)| info.method == Some(tag))
            .map(|(&slot, _)| slot)
            .collect();
        assert_eq!(matches, [expected], "{tag:?}");
    }

    // The table relation is authoritative even with valid constructor metadata.
    vm.ctor_prototype.remove(&ctor);
    vm.link_intrinsics(&full_link_names());
    for symbol in ["iterator", "toStringTag"] {
        let id = vm.well_known_symbol_property_id(symbol).unwrap();
        assert!(vm.ordinary_get_own_descriptor(proto, id).is_none());
    }
}

#[test]
fn intrinsic_identity_full_link_aliases_and_accessors_survive_restore_and_partial_edits() {
    let mut vm = Interp::new();
    vm.link_intrinsics(&full_link_names());
    assert!(!vm.symbol_ids.contains_key("values"));
    let fixed = &vm.intrinsic_link_slots;
    let typed_proto = vm.ctor_prototype[&fixed.typed_array_ctor];
    let accessors = [
        (typed_proto, "toStringTag", fixed.typed_array_tag_getter),
        (
            vm.intrinsics["Promise"],
            "species",
            fixed.promise_species_getter,
        ),
        (
            vm.intrinsics["RegExp"],
            "species",
            fixed.regexp_species_getter,
        ),
        (
            vm.intrinsics["ArrayBuffer"],
            "species",
            fixed.array_buffer_species_getter,
        ),
    ];
    let assert_getters = |vm: &mut Interp| {
        for (owner, symbol, getter) in accessors {
            let id = vm.well_known_symbol_property_id(symbol).unwrap();
            let descriptor = vm.ordinary_get_own_descriptor(owner, id).unwrap();
            assert_eq!(descriptor.get, Some(reference(getter)));
            assert!(
                descriptor
                    .set
                    .is_none_or(|setter| setter.kind == Kind::Undefined)
            );
            assert_eq!(descriptor.enumerable, Some(false));
            assert_eq!(descriptor.configurable, Some(true));
            assert_eq!(descriptor.value, None);
            assert_eq!(descriptor.writable, None);
        }
    };
    assert_aliases(&mut vm, typed_proto);
    assert_getters(&mut vm);
    let floor = vm.installed_names_len;
    let expected_keys = vm.symbol_key_table();
    let names = vm.program_symbol_names().to_vec();
    // Captured from the same program on the pre-lookup boot layout.
    assert_eq!(floor, 77);
    for (name, id) in [
        ("Symbol", 1),
        ("iterator", 3),
        ("Promise", 32),
        ("Uint8Array", 46),
        ("next", 78),
        ("description", 85),
    ] {
        assert_eq!(vm.symbol_ids.get(name), Some(&id));
    }
    let function_state = vm.function_state_snapshot();
    let accessor_state = vm.accessors_snapshot();
    let heap = || {
        crate::value::SlotArena::from_image(
            (0..vm.slots.capacity())
                .map(|index| vm.slots.get(SlotIndex(index)))
                .collect(),
            vm.slots.free_list().to_vec(),
            vm.slots.live_count(),
        )
    };
    let next_slot = heap().alloc(Slot::undefined());
    assert_eq!(next_slot, SlotIndex(1111));
    let chunk_bytes = vm.chunks.raw_vec();
    let meter = vm.meter_state();

    for legacy in [false, true] {
        let mut restored = Interp::new();
        let mut functions = function_state.clone();
        if legacy {
            functions.native_names = None;
        }
        restored
            .restore_snapshot_state(
                heap(),
                crate::value::ChunkArena::from_image(chunk_bytes.clone()),
                vec![],
                names.clone(),
                meter,
            )
            .unwrap();
        restored.restore_function_state(functions).unwrap();
        restored.restore_accessors(accessor_state.clone()).unwrap();
        assert!(restored.restore_symbol_key_table(expected_keys.0, &expected_keys.1));
        assert!(restored.restore_installed_names_floor(floor.try_into().unwrap()));
        assert_eq!(restored.program_symbol_names(), names);
        assert_eq!(restored.symbol_key_table(), expected_keys);
        assert_eq!(restored.installed_names_len, floor);
        assert_aliases(&mut restored, typed_proto);
        assert_getters(&mut restored);
        assert_eq!(restored.slots.alloc(Slot::undefined()), next_slot);
        let (code, symbols) = ironhorse_compile::compile_atoms(
            "[7][Symbol.iterator]().next().value === 7 &&
             new Uint8Array(0)[Symbol.toStringTag] === 'Uint8Array' &&
             Promise[Symbol.species] === Promise &&
             RegExp[Symbol.species] === RegExp &&
             ArrayBuffer[Symbol.species] === ArrayBuffer",
        )
        .unwrap();
        let code = restored
            .relink_crank(&code, &crate::parse_symbols(&symbols))
            .unwrap();
        let outcome = restored.run(&code);
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert_eq!(outcome.result, "true");

        let iterator = restored.well_known_symbol_property_id("iterator").unwrap();
        assert!(restored.delete_own_property(restored.array_proto, iterator));
        let species = restored.well_known_symbol_property_id("species").unwrap();
        let promise = restored.intrinsics["Promise"];
        assert!(restored.delete_own_property(promise, species));
        restored.set_own_unmetered_with_flag(promise, species, Slot::integer(47), 0);
        restored.intern_static_key_unmetered("unrelatedAfterRestore");
        restored.install_pending_intrinsics();
        assert!(
            restored
                .ordinary_get_own_descriptor(restored.array_proto, iterator)
                .is_none()
        );
        assert_eq!(
            restored
                .ordinary_get_own_descriptor(promise, species)
                .unwrap()
                .value,
            Some(Slot::integer(47))
        );
    }
}

#[test]
fn intrinsic_identity_restore_rejects_pruned_or_reused_metadata() {
    for (remove_ctor, replace) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut vm = Interp::new();
        let fixed = &vm.intrinsic_link_slots;
        let ctor = fixed.typed_array_ctor;
        let proto = vm.ctor_prototype[&ctor];
        let getters = [
            fixed.typed_array_tag_getter,
            fixed.promise_species_getter,
            fixed.regexp_species_getter,
            fixed.array_buffer_species_getter,
        ];
        let mut state = vm.function_state_snapshot();
        state.native_names.as_mut().unwrap().retain(|&(owner, _)| {
            (!remove_ctor || owner != ctor.0) && !getters.iter().any(|slot| slot.0 == owner)
        });
        if replace {
            let mut donor = stage_closures(1).function_state_snapshot();
            let mut row = donor.functions.pop().unwrap();
            row.closures = u32::MAX;
            row.name_chunk = u32::MAX;
            state.segments = donor.segments;
            if remove_ctor {
                row.owner = ctor.0;
                state.functions.push(row.clone());
            }
            row.owner = getters[0].0;
            state.functions.push(row.clone());
            row.owner = getters[1].0;
            state.functions.push(row);
            state.functions.sort_unstable_by_key(|row| row.owner);
        }
        vm.restore_function_state(state).unwrap();
        for slot in [getters[0], getters[1]]
            .into_iter()
            .chain(remove_ctor.then_some(ctor))
        {
            assert_eq!(
                vm.functions
                    .get(&slot)
                    .map(|info| (info.native, info.method)),
                replace.then_some((None, None))
            );
        }
        // The constructor-to-prototype relation is still present at restore.
        // Neither a missing row nor a guest callable at the old coordinate
        // may select it for full-link descriptor writes.
        assert_eq!(vm.ctor_prototype.get(&ctor), Some(&proto));
        vm.link_intrinsics(&full_link_names());
        let iterator = vm.well_known_symbol_property_id("iterator").unwrap();
        let tag = vm.well_known_symbol_property_id("toStringTag").unwrap();
        assert_eq!(
            vm.ordinary_get_own_descriptor(proto, iterator).is_some(),
            !remove_ctor
        );
        assert!(vm.ordinary_get_own_descriptor(proto, tag).is_none());
        let species = vm.well_known_symbol_property_id("species").unwrap();
        for name in ["Promise", "RegExp", "ArrayBuffer"] {
            assert!(
                vm.ordinary_get_own_descriptor(vm.intrinsics[name], species)
                    .is_none()
            );
        }
    }
}
