#![forbid(unsafe_code)]

use endo::ironhorse_delivery::Program;
use ironhorse_snapshot::store::MemoryStore;
use ironhorse_store_sqlite::SqliteHeapStore;
use std::path::Path;

fn main() {
    let seed = "globalThis.k = {}; globalThis.m = new Map([[k, {marker: 73}]]);";
    let p = Program::compile_reference(&[("step", "m.get(k).marker;")], 7, seed).unwrap();
    let _memory = MemoryStore::new_reference_publication();
    let path = Path::new("unused.db");
    let _created = SqliteHeapStore::create_reference_publication(path, p.profile());
    let _restored = SqliteHeapStore::open_reference_publication(path, p.profile());
}
