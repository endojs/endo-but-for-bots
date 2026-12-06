use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};

const CASE: &str = r#"
const target = { probe: 7 };
const handler = new Map();
handler.set(target, 31);
const proxy = new Proxy(target, handler);
JSON.parse('{"get":0,"semanticProbe":0}');
if (enabled) {
  new Uint8Array({
    [Symbol.iterator]() {
      return { next() { return { done: true }; } };
    }
  });
}
const output = new Uint8Array(1);
output[0] = proxy.probe;
emit(output);
"#;

fn name_id(vm: &Interp, name: &str) -> Option<usize> {
    vm.program_symbol_names()
        .iter()
        .position(|n| n.as_str() == Some(name))
        .map(|i| i + 1)
}

fn run(locked: bool, enabled: bool) {
    let mut vm = Interp::new();
    let boot = format!(
        "var enabled = {enabled}; void {{ next: 0 }}; {} void 0;",
        if locked { "lockdown();" } else { "" },
    );
    let (code, names) = compile_atoms_goal(&boot, Goal::Script, true).unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&code).completed);
    let (code, names) = compile_atoms_goal(CASE, Goal::Script, true).unwrap();
    let code = vm
        .relink_native_delivery(&code, &parse_symbols(&names))
        .unwrap();
    let floor_before = vm.installed_names_floor();
    let next = name_id(&vm, "next").unwrap();
    let get_before = name_id(&vm, "get");
    assert!(next <= floor_before as usize);
    assert_eq!(get_before.is_some(), locked);
    let outcome = vm
        .run_combined_lookup_delivery_controlled(
            code.into(),
            DeliveryLimits {
                fuel: 1_000_000,
                max_output_records: 1,
                max_output_bytes: 1,
            },
            DeliveryControl::default(),
        )
        .unwrap();
    let floor_after = vm.installed_names_floor();
    let get = name_id(&vm, "get").unwrap();
    let novel = name_id(&vm, "semanticProbe").unwrap();
    assert_eq!(novel <= floor_after as usize, enabled);
    let byte = if locked || enabled { 31 } else { 7 };
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs.len(), 1);
    assert_eq!(outcome.outputs[0].tag, 7);
    assert_eq!(outcome.outputs[0].bytes, [byte]);
    assert_eq!(get <= floor_after as usize, locked || enabled);
    println!(
        "locked={locked} enabled={enabled} next={next} get_before={get_before:?} \
         get_after={get} novel={novel} floor_before={floor_before} floor_after={floor_after} \
         tag=7 byte={byte} raw={} dispatched={}",
        outcome.receipt.raw, outcome.dispatched,
    );
}

#[test]
fn relevant_pending_lookup_is_observable() {
    for locked in [false, true] {
        for enabled in [false, true] {
            run(locked, enabled);
        }
    }
}
