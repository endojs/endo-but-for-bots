use ironhorse_snapshot::{from_snapshot_bytes, MachineSnapshot, Signature};
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits,
    DeliveryOutcome, DeliveryQuota, Interp,
};

const FUEL: u64 = 1_000_000;
const NAMES: &str =
    r#"JSON.parse('{"get":0,"__ironhorseDataVersion":0,"pendingCapacityProbe":0}');"#;

fn source(site: &str) -> String {
    let body = match site {
        "acquired-next" => format!(
            "new Uint8Array({{[Symbol.iterator]() {{
                {NAMES} return [7][Symbol.iterator]();
            }}}});"
        ),
        "intrinsic-array" => format!("{NAMES} new Uint8Array([7]);"),
        _ => unreachable!(),
    };
    format!(
        r#"'use strict';
        const target = {{ probe: 7 }};
        const handler = new Map();
        handler.set(target, 31);
        const proxy = new Proxy(target, handler);
        {body}
        const data = Object.getOwnPropertyDescriptor(Intl, '__ironhorseDataVersion');
        if (typeof data.value !== 'string') throw 1;
        const bytes = new Uint8Array(1);
        bytes[0] = proxy.probe;
        emit(bytes);"#,
    )
}

fn seed(signature: &Signature) -> Vec<u8> {
    let mut vm = Interp::new();
    let (boot, names) = ironhorse_compile::compile_atoms("'use strict'; 0;").unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&boot).completed);
    vm.write_snapshot(signature).unwrap()
}

fn execute(vm: &mut Interp, source: &str, fuel: u64) -> Result<DeliveryOutcome, DeliveryError> {
    let (code, names) = ironhorse_compile::compile_atoms(source).unwrap();
    let names = parse_symbols(&names);
    for forbidden in ["get", "__ironhorseDataVersion"] {
        assert!(!names.iter().any(|name| name.as_str() == Some(forbidden)));
        assert!(!vm
            .program_symbol_names()
            .iter()
            .any(|name| name.as_str() == Some(forbidden)));
    }
    let linked = vm.relink_native_delivery(&code, &names).unwrap();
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

fn success(vm: &Interp, outcome: &DeliveryOutcome) {
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs.len(), 1);
    assert_eq!(outcome.outputs[0].tag, 7);
    assert_eq!(outcome.outputs[0].bytes, [31]);
    assert!(vm.is_quiescent());
    for key in ["get", "__ironhorseDataVersion", "pendingCapacityProbe"] {
        let id = vm
            .program_symbol_names()
            .iter()
            .position(|name| name.as_str() == Some(key))
            .expect("installer input name");
        assert!(id < vm.installed_names_floor() as usize);
    }
    let installed = vm.probe_report_required_install();
    assert!(
        installed.contains(" Map.get=true ")
            && installed.contains("Intl.__ironhorseDataVersion=true")
    );
}

fn main() {
    let signature = Signature::new("ready-capacity-refusal");
    let checkpoint = seed(&signature);
    for site in ["acquired-next", "intrinsic-array"] {
        let source = source(site);
        println!("reference site={site}");
        let mut reference = from_snapshot_bytes(&checkpoint, &signature).unwrap();
        let funded = execute(&mut reference, &source, FUEL).unwrap();
        success(&reference, &funded);
        let expected = reference.write_snapshot(&signature).unwrap();
        println!(
            "reference site={site} raw={} gross={} floor={}",
            funded.receipt.raw,
            funded.gross_raw,
            reference.installed_names_floor()
        );

        for (kind, quota) in [
            ("slot", DeliveryQuota::HeapSlots),
            ("chunk", DeliveryQuota::Heap),
        ] {
            let mut interrupted = from_snapshot_bytes(&checkpoint, &signature).unwrap();
            println!("trial site={site} resource={kind}");
            Interp::probe_limit_required_install(kind);
            let refused = execute(&mut interrupted, &source, FUEL).unwrap_err();
            let DeliveryError::Quota {
                resource,
                limit,
                receipt,
            } = refused
            else {
                panic!("expected logical arena refusal, got {refused:?}");
            };
            assert_eq!(resource, quota);
            assert_eq!(receipt.whole, receipt.raw >> 16);
            assert_eq!(receipt.remaining, FUEL - receipt.whole);
            assert!(!interrupted.is_quiescent());
            assert!(interrupted.write_snapshot(&signature).is_err());
            let partial = interrupted.probe_report_required_install();
            assert!(partial.contains(" Map.get=true "));
            assert!(partial.contains("Intl.__ironhorseDataVersion=false"));
            println!("refusal site={site} quota={resource:?} limit={limit} raw={} whole={} remaining={} quiescent=false {partial}",
                receipt.raw, receipt.whole, receipt.remaining);
            let mut retry = from_snapshot_bytes(&checkpoint, &signature).unwrap();
            let repeated = execute(&mut retry, &source, funded.receipt.whole).unwrap();
            success(&retry, &repeated);
            assert_eq!(repeated.receipt.raw, funded.receipt.raw);
            assert_eq!(repeated.receipt.remaining, 0);
            assert_eq!(repeated.gross_raw, funded.gross_raw);
            assert_eq!(repeated.dispatched, funded.dispatched);
            assert_eq!(retry.write_snapshot(&signature).unwrap(), expected);
            println!("retry site={site} resource={kind} raw={} gross={} remaining=0 byte=31 identical_snapshot=true",
                repeated.receipt.raw, repeated.gross_raw);
        }
    }
    Interp::probe_acquisition_id_exhaustion();
}
