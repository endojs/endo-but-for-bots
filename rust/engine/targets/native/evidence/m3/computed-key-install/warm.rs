use ironhorse_compile::compile_atoms;
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};
use std::{env, rc::Rc, time::Instant};

fn main() {
    let shape = env::args().nth(1).unwrap();
    let (iterations, access, populate) = match shape.as_str() {
        "settled-static" => (30_000, "obj.p", ""),
        "settled-computed" => (30_000, "obj[key]", ""),
        "pending-static" => (256, "obj.p", r#"JSON.parse('{"bench' + i + '":0}');"#),
        "pending-computed" => (256, "obj[key]", r#"JSON.parse('{"bench' + i + '":0}');"#),
        _ => panic!("unknown workload"),
    };
    let mut vm = Interp::new();
    let (boot, symbols) = compile_atoms("'use strict'; lockdown();").unwrap();
    vm.link_intrinsics(&parse_symbols(&symbols));
    assert!(vm.run(&boot).completed);
    let source = format!(
        "'use strict'; const obj = {{p: 7}}, key = 'p'; let sum = 0;
         for (let i = 0; i < {iterations}; i++) {{ {populate} sum += {access}; }}
         if (sum !== 7 * {iterations}) throw 'wrong sum';"
    );
    let (code, names) = compile_atoms(&source).unwrap();
    let linked: Rc<[u8]> = vm
        .relink_native_delivery(&code, &parse_symbols(&names))
        .unwrap()
        .into();
    let limits = DeliveryLimits {
        fuel: 500_000_000,
        max_output_records: 0,
        max_output_bytes: 0,
    };
    let start = Instant::now();
    let outcome = vm
        .run_combined_lookup_delivery_controlled(linked, limits, DeliveryControl::default())
        .unwrap();
    let nanos = start.elapsed().as_nanos();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    println!(
        "{shape}\t{iterations}\t{}\t{}\t{}\t{nanos}",
        outcome.receipt.raw, outcome.gross_raw, outcome.dispatched
    );
}
