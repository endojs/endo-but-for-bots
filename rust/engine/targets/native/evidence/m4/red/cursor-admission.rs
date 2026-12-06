#![forbid(unsafe_code)]

use endo::ironhorse_delivery::Program;
use ironhorse_snapshot::store::MemoryStore;
use ironhorse_store_sqlite::SqliteHeapStore;
use std::path::Path;

fn main() {
    let seed = "globalThis.m = new Map([[1,11],[2,22],[3,33]]);";
    let p = Program::compile_cursor(&[("step", "m.keys().next();")], 7, seed).unwrap();
    let _memory = MemoryStore::new_cursor_publication();
    let path = Path::new("unused.db");
    let _created = SqliteHeapStore::create_cursor_publication(path, p.profile());
    let _restored = SqliteHeapStore::open_cursor_publication(path, p.profile());
}
