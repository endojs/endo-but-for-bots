use super::*;

const DEPENDENCIES: &[(&str, &str)] = &[
    ("slice", "constructor"),
    ("concat", "constructor"),
    ("map", "constructor"),
    ("filter", "constructor"),
    ("union", "size"),
    ("intersection", "size"),
    ("difference", "size"),
    ("symmetricDifference", "size"),
    ("isSubsetOf", "size"),
    ("isSupersetOf", "size"),
    ("isDisjointFrom", "size"),
    ("all", "resolve"),
    ("allSettled", "resolve"),
    ("race", "resolve"),
    ("any", "resolve"),
    ("catch", "then"),
    ("finally", "then"),
    ("resolve", "then"),
];

fn restored_with_duplicates(
    code_names: &[SymbolName],
    triggers: &[&str],
    near_limit: bool,
) -> (Interp, Vec<u16>, u16, u16) {
    let mut vm = Interp::new();
    vm.bind_program_symbols(code_names);
    let constructor = SymbolName::from("Uint8Array");
    vm.install_global_intrinsic_binding(
        &constructor,
        vm.symbol_ids.get(&constructor).copied().unwrap(),
    );

    let trigger_ids: Vec<_> = triggers
        .iter()
        .map(|&name| vm.append_name_key(name))
        .collect();
    let mut names = vm.program_symbol_names().to_vec();
    if near_limit {
        // Keep space for every fixed dependency and later guest execution.
        names.resize(usize::from(vm.next_symbol_key_id) - 256, "padding".into());
    }
    let floor = names.len();
    names.push(SymbolName::from_units(&[
        b'm' as u16,
        b'a' as u16,
        b'p' as u16,
        0xd800,
    ]));
    names.push(format!("symmetricDifference{}", "x".repeat(8192)).into());

    // The first restored positions of these globals both lie above the floor.
    // The copies reverse their order later in the same pending suffix.
    let promise = u16::try_from(names.len() + 1).unwrap();
    names.push("Promise".into());
    names.extend(triggers.iter().rev().copied().map(SymbolName::from));
    let math = u16::try_from(names.len() + 1).unwrap();
    names.extend(["Math", "Math", "Promise"].map(SymbolName::from));

    let meter = vm.meter_state();
    let slots = std::mem::take(&mut vm.slots);
    let chunks = std::mem::take(&mut vm.chunks);
    vm.restore_snapshot_state(slots, chunks, vec![], names, meter)
        .unwrap();
    assert!(vm.restore_installed_names_floor(floor as u32));
    assert!(!vm.symbol_ids.is_positional());
    assert!(!vm.environment.may_have_unrecorded_global_properties);
    assert_eq!(vm.symbol_ids.get("Promise"), Some(&promise));
    assert_eq!(vm.symbol_ids.get("Math"), Some(&math));
    for (&trigger, &id) in triggers.iter().zip(&trigger_ids) {
        assert_eq!(vm.symbol_ids.get(trigger), Some(&id));
    }
    assert!(!vm.environment.global_props.contains_key(&promise));
    assert!(!vm.environment.global_props.contains_key(&math));
    (vm, trigger_ids, promise, math)
}

#[test]
fn repeated_pending_names_match_legacy_positional_installation() {
    let (code, names) = ironhorse_compile::compile_atoms(
        r#""use strict"; if (new Uint8Array([7])[0] !== 7) throw 1;"#,
    )
    .unwrap();
    let names = crate::parse_symbols(&names);

    let cases = DEPENDENCIES
        .iter()
        .map(|&(trigger, dependency)| (vec![trigger], vec![dependency], false))
        .chain([(
            vec!["any", "union", "map", "catch"],
            vec![
                "constructor",
                "size",
                "has",
                "keys",
                "next",
                "value",
                "done",
                "resolve",
                "then",
            ],
            true,
        )]);

    for (triggers, dependencies, near_limit) in cases {
        let (mut current, trigger_ids, promise, math) =
            restored_with_duplicates(&names, &triggers, near_limit);
        let (mut legacy, _, _, _) = restored_with_duplicates(&names, &triggers, near_limit);
        let old_table_len = current.symbol_names.len();
        let old_meter = current.meter_state();
        for &dependency in &dependencies {
            assert_eq!(
                current.symbol_ids.get(dependency),
                None,
                "{triggers:?}: {dependency}"
            );
        }

        // Force the installer that walks the restored positions, retaining
        // every other property of the starting state.
        legacy.environment.may_have_unrecorded_global_properties = true;
        current.install_pending_intrinsics();
        legacy.install_pending_intrinsics();

        assert_eq!(current.meter_state(), old_meter, "{triggers:?}");
        assert_eq!(current.meter_state(), legacy.meter_state(), "{triggers:?}");
        assert_eq!(
            current.program_symbol_names(),
            legacy.program_symbol_names(),
            "{triggers:?}"
        );
        assert_eq!(
            current.installed_names_len, legacy.installed_names_len,
            "{triggers:?}"
        );
        assert_eq!(
            current.environment.global_props, legacy.environment.global_props,
            "{triggers:?}"
        );
        assert_eq!(
            current.environment.binding_names, legacy.environment.binding_names,
            "{triggers:?}"
        );
        assert!(!current.id_space_exhausted, "{triggers:?}");

        // Each dependency is available at this pass's floor. The mixed
        // case also pins their ID order, independent of trigger position.
        let mut previous = old_table_len;
        for dependency in dependencies {
            let id = usize::from(*current.symbol_ids.get(dependency).unwrap());
            assert!(
                previous < id && id <= current.installed_names_len,
                "{triggers:?}: {dependency}"
            );
            previous = id;
        }
        for (&trigger, &id) in triggers.iter().zip(&trigger_ids) {
            assert_eq!(current.symbol_ids.get(trigger), Some(&id));
        }
        for (name, id) in [("Promise", promise), ("Math", math)] {
            let descriptor = current
                .ordinary_get_own_descriptor(current.environment.global_obj, id)
                .unwrap_or_else(|| panic!("missing {name} at its first restored id"));
            assert_eq!(
                descriptor.value.unwrap().value,
                Payload::Reference(current.intrinsics[name])
            );
        }
        assert!(
            current.environment.global_props[&promise] < current.environment.global_props[&math],
            "{triggers:?}"
        );
        assert_eq!(
            current.slots.capacity(),
            legacy.slots.capacity(),
            "{triggers:?}"
        );
        assert_eq!(
            current.slots.free_list(),
            legacy.slots.free_list(),
            "{triggers:?}"
        );
        for i in 0..current.slots.capacity() {
            let index = crate::value::SlotIndex(i);
            if !current.slots.is_free_index(index) {
                assert_eq!(
                    current.slots.get(index),
                    legacy.slots.get(index),
                    "{triggers:?}: slot {i}"
                );
            }
        }
        assert_eq!(
            current.chunks.raw_vec(),
            legacy.chunks.raw_vec(),
            "{triggers:?}"
        );

        let run = |vm: &mut Interp| {
            vm.run_combined_lookup_delivery_controlled(
                code.as_slice().into(),
                crate::DeliveryLimits {
                    fuel: 1_000_000,
                    max_output_records: 0,
                    max_output_bytes: 0,
                },
                crate::DeliveryControl::default(),
            )
            .unwrap()
        };
        let actual = run(&mut current);
        assert_eq!(
            actual.completion,
            crate::DeliveryCompletion::Return,
            "{triggers:?}"
        );
        assert_eq!(actual, run(&mut legacy), "{triggers:?}");
    }
}
