//! Accepted full-container imports exercised by an already-linked computed key.
use ironhorse_snapshot::{
    from_snapshot_bytes, write_machine_unchecked, MachineSnapshot, Signature,
};
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits,
    DeliveryOutcome, Interp,
};

const FUEL: u64 = 1_000_000;
const WORK: &str = r#"'use strict';
    const target = { p: 7 };
    const out = new Uint8Array(1);
    JSON.parse('{"historicalComputedPending":0}');
    out[0] = target[probeKey];
    emit(out);
"#;

fn run(vm: &mut Interp, linked: &[u8], fuel: u64) -> Result<DeliveryOutcome, DeliveryError> {
    vm.run_combined_lookup_delivery_controlled(
        linked.into(),
        DeliveryLimits {
            fuel,
            max_output_records: 1,
            max_output_bytes: 1,
        },
        DeliveryControl::default(),
    )
}

#[test]
fn computed_key_dispatches_on_accepted_historical_name_layouts() {
    let signature = Signature::new("computed-key-historical");
    let mut vm = Interp::new();
    let (boot, names) =
        ironhorse_compile::compile_atoms("'use strict'; lockdown(); globalThis.probeKey = 'p';")
            .unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&boot).completed);
    let (code, names) = ironhorse_compile::compile_atoms(WORK).unwrap();
    // Link before saving the layouts so no host relink can settle them
    // between restore and the armed computed read.
    let linked = vm
        .relink_native_delivery(&code, &parse_symbols(&names))
        .unwrap();
    let image = vm.snapshot_image_for_testing(&signature).unwrap();
    let image_size = image.names.len();
    assert_eq!(vm.installed_names_floor() as usize, image_size);
    let mut duplicate = image.clone();
    assert_eq!(
        duplicate
            .names
            .iter()
            .filter(|n| n.as_str() == Some("all"))
            .count(),
        1
    );
    duplicate.name_floor = Some(vm.installed_names_floor());
    duplicate.names.push("all".into());
    let mut reduced = image;
    let index = reduced
        .names
        .iter()
        .position(|name| name.as_str() == Some("get"))
        .unwrap();
    reduced.name_floor = Some(index.try_into().unwrap());
    let layouts = [
        (
            "canonical",
            vm.write_snapshot(&signature).unwrap(),
            image_size,
            image_size,
        ),
        (
            "duplicate",
            write_machine_unchecked(&duplicate),
            image_size,
            image_size + 1,
        ),
        (
            "reduced-floor",
            write_machine_unchecked(&reduced),
            index,
            image_size,
        ),
    ];
    let mut expected_accounting = None;
    for (layout, bytes, floor, count) in layouts {
        let mut accounting = None;
        for phase in ["funded", "one-short", "exact"] {
            println!("case historical layout={layout} phase={phase}");
            let mut restored = from_snapshot_bytes(&bytes, &signature).expect("accepted container");
            assert_eq!(restored.installed_names_floor() as usize, floor);
            assert_eq!(restored.program_symbol_names().len(), count);
            println!("history restored layout={layout} floor={floor} table={count}");
            let fuel = match (phase, accounting) {
                ("funded", None) => FUEL,
                ("one-short", Some((_, whole, _, _))) => whole - 1,
                ("exact", Some((_, whole, _, _))) => whole,
                _ => unreachable!(),
            };
            let result = run(&mut restored, &linked, fuel);
            if phase == "one-short" {
                let error = result.unwrap_err();
                assert!(matches!(error, DeliveryError::Fuel { .. }));
                println!("refusal historical layout={layout} details={error:?}");
                continue;
            }
            let outcome = result.unwrap();
            assert_eq!(outcome.completion, DeliveryCompletion::Return);
            assert_eq!(outcome.outputs.len(), 1);
            assert_eq!(outcome.outputs[0].tag, 7);
            assert_eq!(outcome.outputs[0].bytes, [7]);
            assert_eq!(restored.installed_names_floor() as usize, count + 1);
            assert_eq!(restored.program_symbol_names().len(), count + 1);
            let bill = (
                outcome.receipt.raw,
                outcome.receipt.whole,
                outcome.gross_raw,
                outcome.dispatched,
            );
            if phase == "exact" {
                assert_eq!(outcome.receipt.remaining, 0);
                assert_eq!(accounting, Some(bill));
            } else {
                accounting = Some(bill);
            }
            assert_eq!(*expected_accounting.get_or_insert(bill), bill);
            println!(
                "result historical layout={layout} phase={phase} raw={} whole={} gross={} dispatched={} end={} output=[7]",
                bill.0, bill.1, bill.2, bill.3, count + 1
            );
        }
    }
}
