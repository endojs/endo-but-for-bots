use std::{env, fs};

fn main() {
    for path in env::args_os().skip(1) {
        let source = fs::read(path).expect("read exact UTF-16LE source");
        let units = source.chunks_exact(2);
        assert!(units.remainder().is_empty());
        let source: Vec<_> = units.map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        let (bytes, symbols) = ironhorse_compile::compile_atoms_units_with_meter(
            &source,
            ironhorse_compile::Goal::Script,
            true,
            ironhorse_compile::ParseMeter::new(),
        )
        .expect("compile frozen Script");
        println!("symbols: {symbols:?}");
        let ops = ironhorse_vm::disassemble(&bytes);
        for ((pc, name), next) in ops.iter().zip(ops.iter().skip(1).map(|op| op.0).chain([bytes.len()])) {
            println!("{pc:4} {name:<25} {:02x?}", &bytes[pc + 1..next]);
        }
    }
}
