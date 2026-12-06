#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::store::MemoryStore;

fn main() {
    for (arm, seed, script) in [
        ("key-seed", "globalThis.m = new Map([[{}, 1]]);", "m.size;"),
        (
            "value-seed",
            "globalThis.m = new Map([[1, {}]]);",
            "m.size;",
        ),
        (
            "key-write",
            "globalThis.m = new Map([[1, 1]]);",
            "m.set({}, 1);",
        ),
        (
            "value-write",
            "globalThis.m = new Map([[1, 1]]);",
            "m.set(1, {});",
        ),
        (
            "plain",
            "globalThis.m = new Map([[1, 1]]);",
            "m.set(1, 73);",
        ),
    ] {
        let program = Program::compile_cursor(&[("step", script)], 7, seed).unwrap();
        let pre = DeliveryMachine::create_indexed(
            MemoryStore::new_cursor_publication(),
            program,
            Limits::default(),
            b"",
        );
        match pre {
            Ok(mut vm) => println!("{arm} delivery {:?}", vm.deliver(1, "step", 100_000)),
            Err(error) => println!("{arm} bootstrap {error:?}"),
        }
    }
}
