use ironhorse_snapshot::{from_snapshot_bytes, MachineSnapshot, Signature};
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};

const FUEL: u64 = 10_000_000;

fn compile(vm: &mut Interp, source: &str) -> Vec<u8> {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let names = parse_symbols(&names);
    assert!(!names.iter().any(|name| name.as_str() == Some("next")));
    vm.relink_native_delivery(&code, &names).unwrap()
}

fn run(vm: &mut Interp, source: &str, fuel: u64) -> (u64, u128) {
    let code = compile(vm, source);
    assert_eq!(
        vm.installed_names_floor() as usize,
        vm.program_symbol_names().len()
    );
    let next = vm
        .program_symbol_names()
        .iter()
        .position(|name| name.as_str() == Some("next"))
        .unwrap()
        + 1;
    let outcome = vm
        .run_combined_lookup_delivery_controlled(
            code.into(),
            DeliveryLimits {
                fuel,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            DeliveryControl::default(),
        )
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    println!(
        "delivery next={next} floor={} table={} raw={} gross={}",
        vm.installed_names_floor(),
        vm.program_symbol_names().len(),
        outcome.receipt.raw,
        outcome.gross_raw,
    );
    (outcome.receipt.raw, outcome.gross_raw)
}

fn fixture(count: usize, site: &str) -> String {
    let names = (0..count)
        .map(|n| format!(r#""pendingD2_{n}":0"#))
        .collect::<Vec<_>>()
        .join(",");
    let parse = format!("JSON.parse('{{{names}}}');");
    let body = match site {
        "source" => format!("{parse} new Uint8Array({{length: 0}});"),
        "next" => format!(
            "const out = new Uint8Array({{[Symbol.iterator]() {{
            {parse} return [7][Symbol.iterator](); }} }});
            if (out.length !== 1 || out[0] !== 7) throw 1;"
        ),
        "array" => format!("{parse} new Uint8Array([7]);"),
        _ => unreachable!(),
    };
    format!("'use strict'; {body}")
}

fn main() {
    let sig = Signature::new("d2-installer-probe");
    let mut vm = Interp::new();
    let (boot, names) = ironhorse_compile::compile_atoms("'use strict'; lockdown();").unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&boot).completed);
    run(
        &mut vm,
        "'use strict'; JSON.parse('{\"earlierD2\":0}');",
        FUEL,
    );
    assert_eq!(
        vm.installed_names_floor() as usize + 1,
        vm.program_symbol_names().len()
    );
    let dependency_spellings = [
        "slice",
        "concat",
        "map",
        "filter",
        "union",
        "intersection",
        "difference",
        "symmetricDifference",
        "isSubsetOf",
        "isSupersetOf",
        "isDisjointFrom",
        "all",
        "allSettled",
        "race",
        "any",
        "catch",
        "finally",
        "resolve",
    ];
    let late = dependency_spellings
        .iter()
        .filter(|&&spelling| {
            vm.program_symbol_names()
                .iter()
                .position(|name| name.as_str() == Some(spelling))
                .is_none_or(|pos| pos >= vm.installed_names_floor() as usize)
        })
        .copied()
        .collect::<Vec<_>>();
    println!("initial not-yet-considered dependencies: {late:?}");
    assert!(late.is_empty());
    let seed = vm.write_snapshot(&sig).unwrap();

    for count in [0, 1, 32, 128] {
        for site in ["source", "next", "array"] {
            let workload = fixture(count, site);
            println!("site={site} names={count} run=funded");
            let mut funded = from_snapshot_bytes(&seed, &sig).unwrap();
            assert_eq!(
                funded.installed_names_floor() as usize + 1,
                funded.program_symbol_names().len()
            );
            let (raw, gross) = run(&mut funded, &workload, FUEL);
            let table = funded.program_symbol_names().len();
            let floor = funded.installed_names_floor() as usize;
            assert_eq!(table - floor, if site == "source" { count } else { 0 });
            assert_eq!(
                table - vm.program_symbol_names().len(),
                count + usize::from(site == "next")
            );
            println!("site={site} names={count} run=exact-replay");
            let mut replay = from_snapshot_bytes(&seed, &sig).unwrap();
            assert_eq!(run(&mut replay, &workload, raw >> 16), (raw, gross));
            assert_eq!(
                replay.write_snapshot(&sig).unwrap(),
                funded.write_snapshot(&sig).unwrap()
            );
        }
    }
}
