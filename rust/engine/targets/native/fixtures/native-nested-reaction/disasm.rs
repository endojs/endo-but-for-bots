use std::{env, fs};
fn main() {
    for path in env::args().skip(1) {
        let source = fs::read_to_string(&path).unwrap();
        let (bytes, atoms) =
            ironhorse_compile::compile_atoms_goal(&source, ironhorse_compile::Goal::Script, true)
                .unwrap();
        println!(
            "{path}: {atoms:?}\n{:?}\n{:#?}",
            bytes,
            ironhorse_vm::disassemble(&bytes)
        );
    }
}
