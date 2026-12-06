use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_vm::{disassemble, parse_symbols_checked, Interp};
use std::{env, fs, path::Path};

fn main() {
    let mut args = env::args_os().skip(1);
    let src = fs::read_to_string(args.next().unwrap()).unwrap();
    let out = args.next().unwrap();
    let out = Path::new(&out);
    let (boot, boot_names) = compile_atoms_goal("lockdown(); void 0;", Goal::Script, true).unwrap();
    fs::write(out.join("boot.code"), &boot).unwrap();
    fs::write(out.join("boot.symbols"), &boot_names).unwrap();
    let (code, symbols) = compile_atoms_goal(&src, Goal::Script, true).unwrap();
    fs::write(out.join("code.bin"), &code).unwrap();
    fs::write(out.join("symbols.bin"), &symbols).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols_checked(&boot_names).unwrap());
    assert!(vm.run_bounded(&boot, 250_000).completed);
    let names = parse_symbols_checked(&symbols).unwrap();
    let linked = vm.relink_native_delivery(&code, &names).unwrap();
    let report = vm.run_bounded(&linked, 10_000);
    assert!(report.completed, "{:?}", report.halt);
    println!(
        "result={} raw={} dispatches={} code={} names={names:?}",
        report.result,
        report.meter_raw_this_run,
        report.dispatched_this_run,
        code.len()
    );
    for (offset, name) in disassemble(&code) {
        println!("{offset} {name}");
    }
}
