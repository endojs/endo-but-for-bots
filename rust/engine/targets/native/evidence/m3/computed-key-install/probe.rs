#![cfg(feature = "native-delivery")]
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::store::MemoryStore;
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};

const FUEL: u64 = 1_000_000;

#[test]
fn locked_published_seed_and_replay() {
    for site in ["static", "computed-read", "computed-write"] {
        for count in [0, 1, 128] {
            let names = (0..count)
                .map(|i| format!(r#""runtimeKeyProbe{i}":{i}"#))
                .collect::<Vec<_>>()
                .join(",");
            let action = match site {
                "static" => "out[0] = target.p;",
                "computed-read" => "out[0] = target[probeKey];",
                "computed-write" => "target[probeKey] = 7; out[0] = target.p;",
                _ => unreachable!(),
            };
            let work = format!(
                "const target = {{ p: 7 }};
                 const out = new Uint8Array(1);
                 JSON.parse('{{{names}}}');
                 {action}
                 emit(out);"
            );
            let program = || {
                Program::compile_combined_lookup(
                    &[
                        ("seed", "globalThis.probeKey = 'p';"),
                        ("work", &work),
                        ("fail", "emit(new Uint8Array(1));"),
                    ],
                    7,
                )
                .unwrap()
            };
            let limits = Limits::default();
            println!("case locked site={site} count={count} phase=prepare");
            let mut machine =
                DeliveryMachine::create(MemoryStore::new(), program(), limits, b"").unwrap();
            machine.deliver(1, "seed", FUEL).unwrap();
            machine.publish([1; 16], b"seed").unwrap();
            println!("case locked site={site} count={count} phase=restore");
            let mut machine =
                DeliveryMachine::resume(machine.into_store(), program(), limits).unwrap();
            println!("case locked site={site} count={count} phase=delivery");
            let receipt = machine.deliver(2, "work", FUEL).unwrap();
            println!("case locked site={site} count={count} phase=recovery");
            assert!(matches!(
                machine.deliver(3, "fail", 0),
                Err(Error::Fuel { .. })
            ));
            let usage = machine.usage();
            assert_eq!(usage.replay_executions, 1);
            assert_eq!(usage.replay_raw, u128::from(receipt.raw));
            machine.publish([2; 16], b"retried").unwrap();
            let published = machine.committed().unwrap();
            let output = &published.pending.last().unwrap().effects;
            assert_eq!(output[0].bytes, [7]);
            println!("result locked site={site} count={count} raw={} whole={} replay_raw={} replay_gross={} replay_dispatches={} output={:?}",
                receipt.raw, receipt.whole, usage.replay_raw, usage.replay_gross_raw, usage.replay_dispatches, output[0].bytes);
        }
    }
}

#[test]
fn unlocked_relevant_name_control() {
    for computed in [false, true] {
        let mut vm = Interp::new();
        let boot = "var probeKey = 'probe'; void 0;";
        let (code, names) = compile_atoms_goal(boot, Goal::Script, true).unwrap();
        vm.link_intrinsics(&parse_symbols(&names));
        vm.install_native_delivery_emit(7).unwrap();
        assert!(vm.run(&code).completed);
        let action = if computed {
            "void target[probeKey];"
        } else {
            "void target.probe;"
        };
        let source = format!(
            r#"
            const target = {{ probe: 7 }};
            const handler = new Map();
            handler.set(target, 31);
            const proxy = new Proxy(target, handler);
            const output = new Uint8Array(1);
            JSON.parse('{{"get":0,"runtimeKeyProbe":0}}');
            {action}
            output[0] = proxy.probe;
            emit(output);
        "#
        );
        let (code, names) = compile_atoms_goal(&source, Goal::Script, true).unwrap();
        let code = vm
            .relink_native_delivery(&code, &parse_symbols(&names))
            .unwrap();
        let floor_before = vm.installed_names_floor();
        assert!(!vm
            .program_symbol_names()
            .iter()
            .any(|n| n.as_str() == Some("get")));
        println!("case unlocked computed={computed} phase=delivery");
        let outcome = vm
            .run_combined_lookup_delivery_controlled(
                code.into(),
                DeliveryLimits {
                    fuel: FUEL,
                    max_output_records: 1,
                    max_output_bytes: 1,
                },
                DeliveryControl::default(),
            )
            .unwrap();
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        let floor_after = vm.installed_names_floor();
        let byte = if computed { 31 } else { 7 };
        assert_eq!(outcome.outputs[0].bytes, [byte]);
        println!("result unlocked computed={computed} floor={floor_before}->{floor_after} raw={} whole={} dispatched={} output={:?}",
            outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched, outcome.outputs[0].bytes);
    }
}
