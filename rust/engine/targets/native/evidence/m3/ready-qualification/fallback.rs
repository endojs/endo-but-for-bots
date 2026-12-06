use ironhorse_snapshot::{
    from_snapshot_bytes, write_machine_unchecked, MachineSnapshot, Signature,
};
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};

fn main() {
    let signature = Signature::new("ready-surface-fallback");
    let mut vm = Interp::new();
    let (boot, names) = ironhorse_compile::compile_atoms("'use strict'; lockdown();").unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&boot).completed);
    let canonical = vm.write_snapshot(&signature).unwrap();
    let image = vm.snapshot_image_for_testing(&signature).unwrap();
    let mut duplicate = image.clone();
    assert_eq!(
        duplicate
            .names
            .iter()
            .filter(|name| name.as_str() == Some("all"))
            .count(),
        1,
    );
    duplicate.name_floor = Some(vm.installed_names_floor());
    duplicate.names.push("all".into());
    let mut partial = image;
    let get = partial
        .names
        .iter()
        .position(|name| name.as_str() == Some("get"))
        .unwrap();
    // Restore accepts a lower historical floor even when matching slots exist.
    partial.name_floor = Some(get.try_into().unwrap());
    let cases = [
        ("canonical", canonical),
        ("duplicate", write_machine_unchecked(&duplicate)),
        ("partial", write_machine_unchecked(&partial)),
    ];
    let source = r#"'use strict';
        const out = new Uint8Array({[Symbol.iterator]() {
            JSON.parse('{"fallbackPendingReady":0}');
            return [7][Symbol.iterator]();
        }});
        if (out.length !== 1 || out[0] !== 7) throw 1;
    "#;
    let mut expected = None;
    for (case, bytes) in cases {
        println!("historical case={case}");
        let mut vm = from_snapshot_bytes(&bytes, &signature).expect("accepted container");
        let restored = vm.installed_names_floor() as usize;
        let restored_count = vm.program_symbol_names().len();
        assert_eq!(restored < restored_count, case != "canonical");
        let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
        let linked = vm
            .relink_native_delivery(&code, &parse_symbols(&names))
            .unwrap();
        let relinked = vm.installed_names_floor() as usize;
        assert_eq!(vm.program_symbol_names().len(), relinked);
        let outcome = vm
            .run_combined_lookup_delivery_controlled(
                linked.into(),
                DeliveryLimits {
                    fuel: 1_000_000,
                    max_output_records: 0,
                    max_output_bytes: 0,
                },
                DeliveryControl::default(),
            )
            .unwrap();
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        assert_eq!(vm.installed_names_floor() as usize, relinked + 1);
        let accounting = (outcome.receipt.raw, outcome.gross_raw, outcome.dispatched);
        if let Some(prev) = expected {
            assert_eq!(accounting, prev, "{case}");
        }
        expected = Some(accounting);
        println!(
            "historical accepted={case} restored={restored}:{restored_count} relinked={relinked} end={} raw={} gross={}",
            vm.installed_names_floor(), outcome.receipt.raw, outcome.gross_raw,
        );
    }
}
