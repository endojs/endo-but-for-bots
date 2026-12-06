//! Real guest mutations through the M4P2 consumer and both publication stores.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;

const INIT: &str = "globalThis.m = new Map([[1,11],[2,22],[3,33]]); globalThis.alias = m;";
const FUEL: u64 = 1_000_000_000;
const SCRIPTS: &[(&str, &str)] = &[
    (
        "A",
        r#"if (alias.set(2,42) !== m || !m.delete(1) || m.delete(1)) throw 1;
      m.set(4,44); emit(new Uint8Array([alias.size, m.get(2), m.get(4)]));"#,
    ),
    (
        "B",
        r#"if (m.size !== 3 || alias.has(1) || m.get(2)!==42 || m.get(4)!==44) throw 2;
      m.clear(); alias.set(1,71); emit(new Uint8Array([m.size,m.get(1)]));
      for (let i=0; i<3000; ++i) {}"#,
    ),
    (
        "inspect",
        "emit(new Uint8Array([m.size,alias.get(1),m.has(2),m.has(3),m.has(4)]));",
    ),
    ("unsupported", "try { m.set('bad', 0); } catch (_) {}"),
    ("clear", "m.clear();"),
    ("reinsert", "m.set(1,77);"),
];
fn catalog() -> Program {
    Program::compile_mutable(SCRIPTS, 7, INIT).unwrap()
}

#[test]
fn mutable_catalog_and_backings_are_explicit() {
    let program = catalog();
    let old = Program::compile_indexed(SCRIPTS, 7, INIT).unwrap();
    assert_ne!(program.profile(), old.profile());
    assert!(
        DeliveryMachine::create_indexed(MemoryStore::new(), program, Limits::default(), b"")
            .is_err()
    );
    assert!(DeliveryMachine::create_indexed(
        MemoryStore::new_mutable_publication(),
        old,
        Limits::default(),
        b""
    )
    .is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mutable.db");
    let store = SqliteHeapStore::create_mutable_publication(&path, catalog().profile()).unwrap();
    drop(DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"seed").unwrap());
    assert!(SqliteHeapStore::open_indexed_publication(&path, catalog().profile()).is_err());
    assert!(SqliteHeapStore::open_mutable_publication(&path, [19; 32]).is_err());
}
