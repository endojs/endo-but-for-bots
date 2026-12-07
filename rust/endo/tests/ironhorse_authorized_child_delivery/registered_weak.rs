//! Dense weak constructors executed in a catalog-mapped child.

use super::{bytes, Atom, FUEL, TAG};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    ChildCatalogArtifact, ChildGrant, ColdVerificationBudget, NativeChildCatalog,
    MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
};
use std::path::Path;

const INSTALL: &str = "globalThis.weakKey = Symbol.for('mapped-weak-key');";
const MAP: &str = r#"
    Promise.resolve().then(() => {
        new WeakMap([[{}, 0], [globalThis.weakKey, 1]]);
        emit(new Uint8Array([9]));
    }).then(() => emit(new Uint8Array([8])), error => {
        emit(new Uint8Array([error.name === "TypeError" ? 1 : 7]));
    }).then(() => emit(new Uint8Array([2])));
"#;
const SET: &str = r#"
    Promise.resolve().then(() => {
        new WeakSet([{}, globalThis.weakKey]);
        emit(new Uint8Array([9]));
    }).then(() => emit(new Uint8Array([8])), error => {
        emit(new Uint8Array([error.name === "TypeError" ? 3 : 7]));
    }).then(() => emit(new Uint8Array([4])));
"#;

fn program() -> Program {
    let (names, sources) = (["install", "map", "set"], [INSTALL, MAP, SET]);
    let mapped = sources.map(|source| Atom::compile(source, MAPPED_SCRIPT_CONTEXT));
    let inputs = mapped.each_ref().map(|atom| ChildCatalogArtifact {
        wire: &atom.wire,
        binding: atom.binding(),
    });
    let grants = mapped.each_ref().map(|atom| ChildGrant {
        child: 1,
        artifact_id: atom.id,
    });
    let mut budget = ColdVerificationBudget::default();
    let catalog =
        NativeChildCatalog::new_combined_with_budget(&inputs, &grants, &mut budget).unwrap();
    let seed = Atom::compile(
        "globalThis.kept = new Map([[1, {}]]); globalThis.child = new Compartment({ __options__: true, globals: { emit } });",
        TRUSTED_SCRIPT_CONTEXT,
    )
    .authorize(&mut budget);
    let entries = names
        .into_iter()
        .zip(sources)
        .map(|(name, source)| {
            let quoted = serde_json::to_string(source).unwrap();
            let atom = Atom::compile(
                &format!("child.evaluate({quoted});"),
                TRUSTED_SCRIPT_CONTEXT,
            );
            (name, atom.authorize(&mut budget))
        })
        .collect();
    Program::authorized_child_allocator_collection(entries, TAG, catalog, seed).unwrap()
}

fn create(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = program();
    let limits = Limits::default();
    let store =
        SqliteHeapStore::create_allocator_collection_publication(path, program.profile_for(limits))
            .unwrap();
    let mut machine =
        DeliveryMachine::create_indexed(store, program, limits, b"quiet seed").unwrap();
    machine.deliver(1, "install", FUEL).unwrap();
    machine
        .publish([1; 16], b"registered child symbol")
        .unwrap();
    machine
}

#[test]
fn mapped_registered_symbol_v1_refuses_both_dense_constructors() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registered-weak.sqlite");
    let machine = create(&path);
    let before = machine.committed().unwrap();
    println!(
        "indexed V1 profile {}",
        ironhorse_vm::sha256::hex(&before.profile)
    );
    machine.into_store().close().unwrap();
    let program = program();
    let limits = Limits::default();
    let store =
        SqliteHeapStore::open_allocator_collection_publication(&path, program.profile_for(limits))
            .unwrap();
    let mut machine = DeliveryMachine::resume_indexed(store, program, limits).unwrap();
    for entry in ["map", "set"] {
        let result = machine.deliver(2, entry, FUEL);
        assert!(
            matches!(result, Err(Error::Engine("native delivery failed"))),
            "{entry}: {result:?}"
        );
        assert_eq!(machine.committed().unwrap(), before);
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.usage().output_records, 0);
    }
    assert!(machine
        .committed()
        .unwrap()
        .pending
        .iter()
        .all(|batch| bytes(batch).is_empty()));
    machine.into_store().close().unwrap();
}
