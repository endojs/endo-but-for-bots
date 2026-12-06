//! Produce the ordinary and M4T1 SQLite fixtures with the historical v38 engine.

use std::{env, fs, path::PathBuf};

use ironhorse_compile::compile_atoms;
use ironhorse_snapshot::{machine::begin_store_session, HeapStore, Signature};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, Interp};

fn main() {
    let directory = PathBuf::from(env::args_os().nth(1).expect("output directory"));
    let ordinary = directory.join("ordinary.sqlite");
    let converted = directory.join("converted.sqlite");
    assert!(
        !ordinary.exists() && !converted.exists(),
        "use a fresh directory"
    );
    fs::create_dir_all(&directory).unwrap();

    let (code, names) = compile_atoms("globalThis.m = new Map([[1, {marker: 1009}]]);").unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&names));
    assert!(vm.run(&code).completed);

    let signature = Signature::new("m4-fixture-source");
    let mut store = SqliteHeapStore::open(&ordinary).unwrap();
    begin_store_session(vm, &signature, &mut store)
        .map_err(|(_, err)| err)
        .unwrap();
    assert_eq!(store.manifest().unwrap().store_schema, 38);
    store.close().unwrap();

    fs::copy(&ordinary, &converted).unwrap();
    let mut store = SqliteHeapStore::open(&converted).unwrap();
    assert_eq!(store.convert_trial_maps(&signature).unwrap(), 1);
    store.close().unwrap();

    let store = SqliteHeapStore::open_trial_maps(&converted).unwrap();
    assert_eq!(store.trial_map_headers().unwrap()[0].count, 1);
    store.close().unwrap();
}
