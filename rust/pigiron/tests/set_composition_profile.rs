#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, load_artifact, resolve_for_profile,
        ScriptProfile,
    },
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, SET_COMPOSITION_FORMAT,
    },
    vm::{create_set_composition_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::SetComposition;
const PREFIX: &str = "out(new Uint8Array([42]));";
const LOOKUP: &str = "new Set([42]).has(42);";

fn head(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: SET_COMPOSITION_FORMAT.into(),
        consumer: Vec::new(),
    }
}

#[test]
fn header_grants_and_cold_resolution_require_the_exact_profile() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_set_composition_compartment(&mut group, 1, &[]).unwrap();
    let old = compile_artifact_for_profile(LOOKUP, ScriptProfile::DurableSet).unwrap();
    let new = compile_artifact_for_profile(LOOKUP, PROFILE).unwrap();
    assert_eq!(
        new.bytes()[8..20],
        [1, 0, 25, 0, 1, 0, 0, 0, 255, 255, 255, 1]
    );
    assert_ne!(old.identity(), new.identity());
    assert!(install_for_profile(&mut group, 1, &old, PROFILE).is_err());
    for (index, replacement) in [(10, 24), (12, 0), (16, 254), (19, 0), (19, 3)] {
        let mut bytes = new.bytes().to_vec();
        bytes[index] = replacement;
        assert!(load_artifact(&bytes).is_err());
    }
    install_for_profile(&mut group, 1, &new, PROFILE).unwrap();
    assert!(matches!(
        group.commit(head("setup"), &[]),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("setup")).unwrap();
    let program = resolve_for_profile(&mut group, 1, LOOKUP, PROFILE).unwrap();
    assert_eq!(program.identity(), Some(new.identity()));
    assert_eq!(program.profile(), PROFILE);
    assert!(resolve_for_profile(&mut group, 1, LOOKUP, ScriptProfile::DurableSet).is_err());
}

fn check_invalidated_prefix(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_set_composition_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let prefix = compile_artifact_for_profile(PREFIX, PROFILE).unwrap();
    let lookup = compile_artifact_for_profile(LOOKUP, PROFILE).unwrap();
    for artifact in [&prefix, &lookup] {
        install_for_profile(&mut group, 1, artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        group.commit(head("setup"), &[]),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("setup")).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, PREFIX, 1000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    // A bounded read succeeds but verification detects that the bytes do not
    // match the grant. The adapter itself has seen no I/O failure.
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Code,
                key: lookup.identity().to_vec(),
            },
            prefix.bytes().to_vec(),
        )])
        .unwrap();
    assert_eq!(
        run_delivery(&mut group, 1, LOOKUP, 1000).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    // Acquire a new writer while the failed handle is still in scope.
    let mut retry = store
        .begin(Some("setup"))
        .expect("failed group must release writer");
    group.discard().unwrap();
    assert!(matches!(
        run_delivery(&mut retry, 1, LOOKUP, 1000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        retry.commit(head("replayed"), &[]),
        Publication::Committed(_)
    ));
    let after = store.snapshot().unwrap().unwrap();
    assert_eq!(after.frontier, "1");
    assert!(store.batch(&after, "replayed").unwrap().is_none());
}

#[test]
fn raw_delivery_aborts_the_memory_group_on_invalid_code() {
    check_invalidated_prefix(&MemoryStore::new());
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn raw_delivery_releases_the_sqlite_writer_on_invalid_code() {
    let fixture = cold::Fixture::new();
    let store = pigiron::sqlite::SqliteStore::open(fixture.path()).unwrap();
    check_invalidated_prefix(&store);
}
