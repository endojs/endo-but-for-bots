//! Dense weak constructors executed in a catalog-mapped child.

use super::{bytes, explicit_root_throw::retry_exact, Atom, FUEL, TAG};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::StoreError;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    ChildCatalogArtifact, ChildCatalogVersion, ChildGrant, ColdVerificationBudget,
    NativeChildCatalog, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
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

fn program(version: ChildCatalogVersion) -> Program {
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
    let catalog = NativeChildCatalog::new_combined_versioned_with_budget(
        version,
        &inputs,
        &grants,
        &mut budget,
    )
    .unwrap();
    let digest = match version {
        ChildCatalogVersion::V1 => {
            "8c1b61c4d671c2bbff0028b4f09c88348621d24d8929f8f1888f59369c9478ac"
        }
        ChildCatalogVersion::V2 => {
            "b222f13eb2c21998cf7d830e45b148f3a482264b08013f8f39d9192ad0acc92c"
        }
    };
    assert_eq!(ironhorse_vm::sha256::hex(&catalog.digest()), digest);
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

fn create(path: &Path, version: ChildCatalogVersion) -> DeliveryMachine<SqliteHeapStore> {
    let program = program(version);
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

fn reopen(path: &Path, version: ChildCatalogVersion) -> DeliveryMachine<SqliteHeapStore> {
    let program = program(version);
    let limits = Limits::default();
    let store =
        SqliteHeapStore::open_allocator_collection_publication(path, program.profile_for(limits))
            .unwrap();
    DeliveryMachine::resume_indexed(store, program, limits).unwrap()
}

#[test]
fn mapped_registered_symbol_v1_refuses_both_dense_constructors() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registered-weak.sqlite");
    let machine = create(&path, ChildCatalogVersion::V1);
    let before = machine.committed().unwrap();
    machine.into_store().close().unwrap();
    let mut machine = reopen(&path, ChildCatalogVersion::V1);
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

#[test]
fn mapped_registered_symbol_v2_retries_and_reopens() {
    let version = ChildCatalogVersion::V2;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("registered-weak.sqlite");
    let funded_path = directory.path().join("funded.sqlite");
    let machine = create(&path, version);
    let before = machine.committed().unwrap();
    machine.into_store().close().unwrap();
    std::fs::copy(&path, &funded_path).unwrap();

    let mut funded = reopen(&funded_path, version);
    let map = funded.deliver(2, "map", FUEL).unwrap();
    let set = funded.deliver(3, "set", FUEL).unwrap();
    funded
        .publish([3; 16], b"handle weak constructor errors")
        .unwrap();
    let reference = funded.committed().unwrap();
    funded.into_store().close().unwrap();

    let mut machine = reopen(&path, version);
    assert_eq!(machine.committed().unwrap(), before);
    assert_eq!(machine.deliver(2, "map", FUEL).unwrap(), map);
    let refusal = retry_exact(&mut machine, &before, 3, "set", set, 2, &[map]);
    println!("indexed map={map:?} set={set:?} set_refusal={refusal:?}");
    machine
        .publish([3; 16], b"handle weak constructor errors")
        .unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 3);
    let [batch] = published.pending.as_slice() else {
        panic!("expected one output batch");
    };
    assert_eq!(bytes(batch), [&[1][..], &[2], &[3], &[4]]);
    super::assert_matching_publications(&reference, &published);
    machine.into_store().close().unwrap();

    let mut machine = reopen(&path, version);
    assert_eq!(machine.committed().unwrap(), published);
    assert_eq!(machine.deliver(4, "map", FUEL).unwrap().raw, map.raw);
    machine.publish([4; 16], b"cold mapped probe").unwrap();
    let cold = machine.committed().unwrap();
    assert_eq!(bytes(cold.pending.last().unwrap()), [&[1][..], &[2]]);
    machine.into_store().close().unwrap();
}

#[test]
fn mapped_registered_symbol_catalog_versions_refuse_crossed_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let limits = Limits::default();
    for (correct, crossed) in [
        (ChildCatalogVersion::V1, ChildCatalogVersion::V2),
        (ChildCatalogVersion::V2, ChildCatalogVersion::V1),
    ] {
        let path = directory
            .path()
            .join(format!("registered-weak-{correct:?}.sqlite"));
        let machine = create(&path, correct);
        let before = machine.committed().unwrap();
        machine.into_store().close().unwrap();
        let original = std::fs::read(&path).unwrap();
        let wrong = program(crossed);
        let wrong_profile = wrong.profile_for(limits);
        assert_ne!(before.profile, wrong_profile);
        println!(
            "indexed {correct:?} profile {}",
            ironhorse_vm::sha256::hex(&before.profile)
        );
        assert!(matches!(
            SqliteHeapStore::open_allocator_collection_publication(&path, wrong_profile),
            Err(StoreError::Snapshot(
                ironhorse_snapshot::SnapshotError::SignatureMismatch { .. }
            ))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let store =
            SqliteHeapStore::open_allocator_collection_publication(&path, before.profile).unwrap();
        assert!(matches!(
            DeliveryMachine::resume_indexed(store, wrong, limits),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication open mode"
            )))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let machine = reopen(&path, correct);
        assert_eq!(machine.committed().unwrap(), before);
        assert_eq!(machine.usage().inputs, 0);
        machine.into_store().close().unwrap();
    }
}
