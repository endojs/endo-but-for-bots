use ironhorse_snapshot::{
    from_snapshot_bytes, write_machine_unchecked, MachineSnapshot, Signature,
};
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp, SymbolName,
};

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 10_000_000,
    max_output_records: 0,
    max_output_bytes: 0,
};

fn run(vm: &mut Interp, source: &str) -> u64 {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let names = parse_symbols(&names);
    assert!(!names.iter().any(|name| name.as_str() == Some("next")));
    let linked = vm.relink_native_delivery(&code, &names).unwrap();
    assert_eq!(
        vm.installed_names_floor() as usize,
        vm.program_symbol_names().len(),
    );
    let outcome = vm
        .run_combined_lookup_delivery_controlled(linked.into(), LIMITS, DeliveryControl::default())
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    outcome.receipt.raw
}

fn measure_long_names(canonical: &[u8], duplicate: &[u8], signature: &Signature) {
    let source = r#"'use strict';
        const out = new Uint8Array({[Symbol.iterator]() {
            JSON.parse('{"' + 'é'.repeat(32768) + '":0,"\\ud800":0}');
            return [7][Symbol.iterator]();
        }});
        if (out.length !== 1 || out[0] !== 7) throw 1;"#;
    let mut canonical_raw = None;
    for (layout, image) in [("canonical", canonical), ("duplicate", duplicate)] {
        let mut restored = from_snapshot_bytes(image, signature).expect("accepted snapshot");
        println!("case={layout} fresh=long-non-ascii-and-lone-surrogate");
        let raw = run(&mut restored, source);
        println!("raw={raw}");
        let names = restored.program_symbol_names();
        assert_eq!(names[names.len() - 2].as_bytes().len(), 65_536);
        assert_eq!(names[names.len() - 1].to_units(), [0xd800]);
        if let Some(expected) = canonical_raw {
            assert_eq!(raw, expected);
        }
        canonical_raw = Some(raw);
    }
}

fn measure_mixed_relink(signature: &Signature) {
    println!("case=mixed-duplicate-trigger boundary=pre-arm-relink");
    let mut vm = Interp::new();
    let (seed, names) =
        ironhorse_compile::compile_atoms(r#"'use strict'; JSON.parse('{"all":0}'); 0;"#).unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&seed).completed);
    let mut image = vm.snapshot_image_for_testing(signature).unwrap();
    let all = image
        .names
        .iter()
        .position(|name| name.as_str() == Some("all"))
        .unwrap();
    assert!(!image
        .names
        .iter()
        .any(|name| name.as_str() == Some("resolve")));
    assert!(!image
        .names
        .iter()
        .any(|name| name.as_str() == Some("union")));
    image.name_floor = Some((all + 1).try_into().unwrap());
    image.names.extend([
        "all".into(),
        "é".repeat(32_768).into(),
        "union".into(),
        SymbolName::from_units(&[0xd800]),
    ]);
    let before = image.names.len();
    let mut restored = from_snapshot_bytes(&write_machine_unchecked(&image), signature).unwrap();
    let (code, names) = ironhorse_compile::compile_atoms("'use strict'; 0;").unwrap();
    restored
        .probe_relink_for_installer(&code, &parse_symbols(&names))
        .expect("accepted relink");
    let appended: Vec<_> = restored.program_symbol_names()[before..]
        .iter()
        .map(|name| name.as_str().expect("ASCII dependency"))
        .collect();
    assert!(appended.contains(&"resolve"));
    println!(
        "appended={appended:?} floor={} names={}",
        restored.installed_names_floor(),
        restored.program_symbol_names().len()
    );
    let source = r#"'use strict';
        if (typeof Promise.resolve !== "function" ||
            typeof Promise.all !== "undefined" ||
            typeof Set.prototype.union !== "function") throw 1;"#;
    run(&mut restored, source);
}

fn main() {
    let sig = Signature::new("d2-installer-physical-work");
    let mut vm = Interp::new();
    let (boot, names) = ironhorse_compile::compile_atoms("'use strict'; lockdown();").unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&boot).completed);
    let canonical = vm.write_snapshot(&sig).unwrap();
    let mut changed = vm.snapshot_image_for_testing(&sig).unwrap();
    let established = changed
        .names
        .iter()
        .position(|name| name.as_str() == Some("all"))
        .unwrap();
    let floor = changed.name_floor.unwrap_or(changed.names.len() as u32);
    assert!((established as u32) < floor);
    changed.name_floor = Some(floor);
    changed.names.push("all".into());
    let duplicate = write_machine_unchecked(&changed);

    for count in [0, 1, 32, 128] {
        let names: Vec<String> = (0..count).map(|n| format!("probePending{n:03}")).collect();
        let json = names
            .iter()
            .map(|name| format!(r#""{name}":0"#))
            .collect::<Vec<_>>()
            .join(",");
        let source = format!(
            r#"'use strict';
            const out = new Uint8Array({{[Symbol.iterator]() {{
                JSON.parse('{{{json}}}');
                return [7][Symbol.iterator]();
            }}}});
            if (out.length !== 1 || out[0] !== 7) throw 1;"#
        );
        let mut raw = None;
        for (layout, image) in [("canonical", &canonical), ("duplicate", &duplicate)] {
            let mut restored = from_snapshot_bytes(image, &sig).expect("accepted snapshot");
            assert_eq!(
                restored
                    .program_symbol_names()
                    .iter()
                    .filter(|name| name.as_str() == Some("all"))
                    .count(),
                if layout == "canonical" { 1 } else { 2 },
            );
            println!("case={layout} fresh={count}");
            let debit = run(&mut restored, &source);
            println!("raw={debit}");
            if let Some(canonical_debit) = raw {
                assert_eq!(canonical_debit, debit);
            }
            raw = Some(debit);
        }

        println!("case=unrecorded-global fresh={count} extra_pending_own_global=1");
        Interp::probe_shared_restore(&names.iter().map(|name| name.as_str()).collect::<Vec<_>>());
    }
    measure_long_names(&canonical, &duplicate, &sig);
    measure_mixed_relink(&sig);
}
