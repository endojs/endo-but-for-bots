use super::{Atom, Packet, FUEL, TAG};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    ChildCatalogArtifact, ChildGrant, ColdVerificationBudget, NativeChildCatalog,
    MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES, MAX_CATALOG_ARTIFACTS, TRUSTED_SCRIPT_CONTEXT,
};
use std::fs;
use std::path::Path;

fn empty_catalog() -> NativeChildCatalog {
    NativeChildCatalog::new_combined_with_budget(&[], &[], &mut ColdVerificationBudget::default())
        .unwrap()
}

#[test]
fn program_remains_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Program>();
}

#[test]
fn authorized_child_program_admits_one_packet_even_with_separately_verified_handles() {
    let atom = Atom::compile("0;", TRUSTED_SCRIPT_CONTEXT);
    let own = || atom.authorize(&mut ColdVerificationBudget::default());
    let catalog = empty_catalog();

    assert!(matches!(
        Program::authorized_child_allocator_collection(
            vec![("same", own()), ("same", own())],
            TAG,
            catalog.clone(),
            own(),
        ),
        Err(Error::Rejected("missing, duplicate or non-ASCII entry"))
    ));

    let names: Vec<_> = (0..MAX_CATALOG_ARTIFACTS)
        .map(|i| format!("step{i}"))
        .collect();
    let entries = |count| {
        names[..count]
            .iter()
            .map(|name| (name.as_str(), own()))
            .collect()
    };
    assert!(Program::authorized_child_allocator_collection(
        entries(MAX_CATALOG_ARTIFACTS - 1),
        TAG,
        catalog.clone(),
        own(),
    )
    .is_ok());
    assert!(matches!(
        Program::authorized_child_allocator_collection(
            entries(MAX_CATALOG_ARTIFACTS),
            TAG,
            catalog.clone(),
            own(),
        ),
        Err(Error::Capacity("authorized child entry count"))
    ));

    let mapped = Atom::compile("globalThis.home;", MAPPED_SCRIPT_CONTEXT);
    let mapped_catalog = NativeChildCatalog::new_combined_with_budget(
        &[ChildCatalogArtifact {
            wire: &mapped.wire,
            binding: mapped.binding(),
        }],
        &[ChildGrant {
            child: 1,
            artifact_id: mapped.id,
        }],
        &mut ColdVerificationBudget::default(),
    )
    .unwrap();
    assert!(Program::authorized_child_allocator_collection(
        entries(MAX_CATALOG_ARTIFACTS - 2),
        TAG,
        mapped_catalog.clone(),
        own(),
    )
    .is_ok());
    assert!(matches!(
        Program::authorized_child_allocator_collection(
            entries(MAX_CATALOG_ARTIFACTS - 1),
            TAG,
            mapped_catalog,
            own(),
        ),
        Err(Error::Capacity("authorized child entry count"))
    ));

    // The canonical name length field also consumes bytes. Full packet size
    // succeeds, and a one-byte extension does not enter the adapter.
    let max_name_bytes = MAX_ARTIFACT_BYTES - 2 * own().wire_bytes() - size_of::<u64>();
    let exact = "a".repeat(max_name_bytes);
    assert!(Program::authorized_child_allocator_collection(
        vec![(&exact, own())],
        TAG,
        catalog.clone(),
        own(),
    )
    .is_ok());
    let oversized = exact + "a";
    assert!(matches!(
        Program::authorized_child_allocator_collection(
            vec![(&oversized, own())],
            TAG,
            catalog.clone(),
            own(),
        ),
        Err(Error::Capacity("authorized child entry name bytes"))
    ));

    // Each large driver independently verifies under the cold envelope cap.
    // A constructor that counted only names or handle pointers would admit all.
    let source =
        "let k = kept.size;".to_owned() + &"k += 1; kept.set(k, { marker: k });".repeat(110) + "0;";
    let large = Atom::compile(&source, TRUSTED_SCRIPT_CONTEXT);
    let large_entry = || large.authorize(&mut ColdVerificationBudget::default());
    let large_bytes = large_entry().wire_bytes();
    let count = MAX_ARTIFACT_BYTES / large_bytes + 1;
    assert!(count < MAX_CATALOG_ARTIFACTS);
    let oversized_entries = names[..count]
        .iter()
        .map(|name| (name.as_str(), large_entry()))
        .collect();
    assert!(matches!(
        Program::authorized_child_allocator_collection(oversized_entries, TAG, catalog, own(),),
        Err(Error::Capacity("authorized child artifact bytes"))
    ));
}

fn assert_unstamped(path: &Path) {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let id: u32 = db
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    let tables: u32 = db
        .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
        .unwrap();
    assert_eq!((id, tables), (0, 0));
}

#[test]
fn unauthorized_route_and_seed_leave_no_bootstrap_or_resume_write() {
    let limits = Limits::default();
    let packet = Packet::frozen();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wrong-create.sqlite");
    let program = packet.program();
    let store =
        SqliteHeapStore::create_allocator_collection_publication(&path, program.profile()).unwrap();
    assert!(matches!(
        DeliveryMachine::create(store, program, limits, b""),
        Err(Error::Rejected(
            "wrong native delivery entry point for program"
        ))
    ));
    assert_unstamped(&path);

    let path = dir.path().join("primitive-seed.sqlite");
    let seed = Atom::compile("42;", TRUSTED_SCRIPT_CONTEXT)
        .authorize(&mut ColdVerificationBudget::default());
    let program =
        Program::authorized_child_allocator_collection(Vec::new(), TAG, empty_catalog(), seed)
            .unwrap();
    let store =
        SqliteHeapStore::create_allocator_collection_publication(&path, program.profile()).unwrap();
    assert!(matches!(
        DeliveryMachine::create_indexed(store, program, limits, b""),
        Err(Error::Store(StoreError::Unsupported(
            "mutable publication requires a nonempty Map seed"
        )))
    ));
    assert_unstamped(&path);

    let path = dir.path().join("wrong-resume.sqlite");
    let program = packet.program();
    let profile = program.profile();
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let machine = DeliveryMachine::create_indexed(store, program, limits, b"seed").unwrap();
    machine.into_store().close().unwrap();
    let committed = fs::read(&path).unwrap();
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    assert!(matches!(
        DeliveryMachine::resume(store, packet.program(), limits),
        Err(Error::Rejected(
            "wrong native delivery entry point for program"
        ))
    ));
    assert_eq!(fs::read(&path).unwrap(), committed);
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    let machine = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    assert_eq!(machine.committed().unwrap().transaction, b"seed");
}

#[test]
fn child_staging_respects_existing_group_limit_and_leaves_prefix_publishable() {
    let packet = Packet::frozen();
    let limits = Limits {
        max_inputs: 1,
        ..Limits::default()
    };
    let mut machine = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        packet.program(),
        limits,
        b"seed",
    )
    .unwrap();
    let before = machine.committed().unwrap();
    machine.deliver(1, "point", FUEL).unwrap();
    let staged = machine.usage();
    assert!(matches!(
        machine.deliver(2, "fulfill", FUEL),
        Err(Error::Capacity("input count"))
    ));
    assert_eq!(machine.usage().inputs, 1);
    assert_eq!(machine.usage().recovery_spent, staged.recovery_spent);
    assert_eq!(machine.committed().unwrap(), before);
    machine.publish([5; 16], b"prefix").unwrap();
    let after = machine.committed().unwrap();
    assert_eq!(after.frontier, 1);
    assert_eq!(after.pending[0].effects[0].bytes, [2, 2, 0, 7, 1]);
}

#[test]
fn mapped_relink_reserve_has_an_exact_public_capacity_boundary() {
    let mut packet = Packet::frozen();
    let source: serde_json::Value = serde_json::from_str(super::COMBINED).unwrap();
    packet.entries.push((
        "mapped",
        Atom::compile(
            source["trusted"]["mappedReopen"].as_str().unwrap(),
            TRUSTED_SCRIPT_CONTEXT,
        ),
    ));
    let build = |max_recovery_work| {
        DeliveryMachine::create_indexed(
            MemoryStore::new_allocator_collection_publication(),
            packet.program(),
            Limits {
                max_recovery_work,
                ..Limits::default()
            },
            b"seed",
        )
        .unwrap()
    };
    // Freeze the two recovery components for this admitted fixture. Use the
    // fixed total for the public limit check instead of calibrating it from
    // the candidate's reservation at runtime.
    const BASE_RESERVE: u128 = 3_765_096_251;
    const MAPPED_RELINK_RESERVE: u128 = 481_477_263_360;
    const EXACT_RESERVE: u128 = BASE_RESERVE + MAPPED_RELINK_RESERVE;
    let mut funded = build(Limits::default().max_recovery_work);
    let receipt = funded.deliver(1, "mapped", FUEL).unwrap();
    assert!(matches!(
        funded.deliver(2, "mapped", 0),
        Err(Error::Fuel { .. })
    ));
    let replay = funded.usage();
    assert_eq!(replay.replay_executions, 1);
    assert_eq!(
        replay.replay_gross_raw * (1 + u128::from(u16::MAX)),
        MAPPED_RELINK_RESERVE,
    );

    let mut short = build(EXACT_RESERVE - 1);
    let predecessor = short.committed().unwrap();
    let result = short.deliver(1, "mapped", FUEL);
    assert!(
        matches!(result, Err(Error::Capacity("extended recovery work"))),
        "one unit below the mapped relink quote admitted A: {result:?}"
    );
    assert_eq!(short.usage().inputs, 0);
    assert_eq!(short.usage().recovery_attempts, 1);
    assert_eq!(short.committed().unwrap(), predecessor);

    let mut exact = build(EXACT_RESERVE);
    assert_eq!(exact.deliver(1, "mapped", FUEL).unwrap(), receipt);
    assert_eq!(exact.usage().recovery_reserve, EXACT_RESERVE);
    exact.publish([6; 16], b"mapped").unwrap();
    assert_eq!(
        exact.committed().unwrap().pending[0].effects[0].bytes,
        [7, 1]
    );
}
