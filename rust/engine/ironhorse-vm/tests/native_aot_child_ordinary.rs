//! Ordinary compiler controls for the frozen child delivery sources.

mod common;

use std::{env, fs, path::Path, rc::Rc};

use ironhorse_compile::{compile_atoms_budgeted_firewalled, compile_atoms_goal, Goal};
use ironhorse_vm::{
    disassemble, parse_symbols_checked, CompiledSource, Interp, Machine, SourceCompileError,
    SourceCompiler,
};

// Feed the same strict Script compiler output through the legacy bridge to
// distinguish the VM's Eval and Script declaration instantiation paths.
struct ScriptCompiler;

impl SourceCompiler for ScriptCompiler {
    fn compile_source(
        &self,
        source: &str,
        strict: bool,
        raw_budget: u64,
        charge: &mut dyn FnMut(u64) -> bool,
    ) -> Result<CompiledSource, SourceCompileError> {
        let atoms =
            compile_atoms_budgeted_firewalled(source, Goal::Script, strict, raw_budget, charge)
                .expect("the frozen Script must compile");
        Ok(CompiledSource {
            bytecode: atoms.bytecode,
            symbols: atoms.symbols,
            parse_meter_raw: atoms.parse_meter_raw,
            parse_computrons: atoms.parse_computrons,
        })
    }
}

const SOURCES: &[(&str, &str)] = &[
    (
        "home",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/home.js"),
    ),
    (
        "install",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/install.js"),
    ),
    (
        "lexical",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/lexical.js"),
    ),
    (
        "seed",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/seed.js"),
    ),
    (
        "invoke",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/invoke.js"),
    ),
    (
        "second",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/second.js"),
    ),
    (
        "refusals",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/refusals.js"),
    ),
    (
        "authority",
        include_str!("../../targets/native/fixtures/native-aot-child-delivery/authority.js"),
    ),
];

#[test]
fn compiled_atoms() {
    for (name, source) in SOURCES {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let names = parse_symbols_checked(&symbols).unwrap();
        println!("{name} bytes={} symbols={names:?}", code.len());
        for (offset, opcode) in disassemble(&code) {
            println!("{offset} {opcode}");
        }
        if let Some(directory) = env::var_os("IH_CHILD_ORDINARY_DUMP") {
            let directory = Path::new(&directory);
            fs::write(directory.join(format!("{name}.code")), &code).unwrap();
            fs::write(directory.join(format!("{name}.symbols")), &symbols).unwrap();
        }
    }
}

#[test]
fn strict_script_and_legacy_eval_declarations_are_distinct() {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(|| {
            let install = SOURCES[1].1;
            let query = r#""use strict";
                Object.getOwnPropertyDescriptor(globalThis, "mappedMarker").configurable;
            "#;
            let run = |vm: &mut Interp, source: &str| {
                let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
                let names = parse_symbols_checked(&symbols).unwrap();
                vm.link_intrinsics(&names);
                let outcome = vm.run_script_shared(code.into());
                assert!(outcome.completed, "{:?}", outcome.halt);
                outcome.result
            };
            let machine = Machine::new();
            let compartment = machine.new_compartment();
            let execute = |source: &str| {
                let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
                let outcome = compartment.evaluate_with_symbols(&code, &symbols);
                assert!(outcome.completed, "{:?}", outcome.halt);
                outcome.result
            };
            execute(install);
            assert_eq!(execute(query), "false");

            let mut vm = Interp::new();
            let legacy = format!(
                r#""use strict";
                const child = new Compartment();
                child.evaluate('{install}');
                const marker = Object.getOwnPropertyDescriptor(child.globalThis, "mappedMarker");
                marker === undefined ? "absent" : String(marker.configurable);
                "#
            );
            vm.set_source_compiler(Rc::new(ScriptCompiler));
            assert_eq!(run(&mut vm, &legacy), "true");

            let mut vm = Interp::new();
            vm.set_source_compiler(Rc::new(common::TestCompiler));
            assert_eq!(run(&mut vm, &legacy), "absent");
        })
        .unwrap()
        .join()
        .unwrap();
}
