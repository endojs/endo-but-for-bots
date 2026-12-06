//! Baseline for verified child delivery on a record-backed publication.
#![forbid(unsafe_code)]

mod common;

use std::{cell::RefCell, rc::Rc};

use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::{
    machine::{bootstrap_mutable_publication, resume_paired_indexed_publication_at},
    publication::PublicationProfile,
    store::{
        chunk_extent_count, free_seg_count, slot_page_count, HeapStore, MemoryStore, StoreError,
        StoreManifest, STORE_SCHEMA_VERSION,
    },
    Signature, Version,
};
use ironhorse_store_sqlite::{collection_publication_signature, SqliteHeapStore};
use ironhorse_vm::{
    aot::{
        combined_source_digest, compiled_combined_metadata, AuthorizedCombinedScript,
        ChildCatalogArtifact, ChildGrant, ColdVerificationBudget, NativeChildCatalog,
        SourceBinding, VerifiedCombinedScript, COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT,
        TRUSTED_SCRIPT_CONTEXT,
    },
    sha256::{hex, Sha256},
    trial_map::successor::{reference_key, Base, Row},
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, Halt, Interp,
    NativeCollectionGeometry, Payload, Slot,
};
use serde_json::Value;

const INPUTS: &str =
    include_str!("../../../engine/targets/native/fixtures/native-aot-indexed-child/inputs.json");
const CHILD_INPUTS: &str =
    include_str!("../../../engine/targets/native/fixtures/native-aot-trial/combined-inputs.json");

struct Script {
    context: u16,
    source: Vec<u16>,
    wire: Vec<u8>,
    id: [u8; 32],
}

impl Script {
    fn compile(context: u16, source: &str) -> Self {
        let source: Vec<_> = source.encode_utf16().collect();
        let (code, symbols) =
            compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new()).unwrap();
        let metadata = compiled_combined_metadata(&code, &symbols).unwrap();
        let wire = envelope(
            COMBINED_PROFILE,
            combined_source_digest(context, &source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let id = *VerifiedCombinedScript::verify(&wire).unwrap().artifact_id();
        Self {
            context,
            source,
            wire,
            id,
        }
    }

    fn binding(&self) -> SourceBinding<'_> {
        SourceBinding {
            artifact_id: self.id,
            context: self.context,
            entry: 0,
            source: &self.source,
        }
    }

    fn authorize<'a>(
        &'a self,
        verified: &'a VerifiedCombinedScript<'a>,
    ) -> AuthorizedCombinedScript<'a, 'a> {
        verified
            .authorize_root(&self.binding(), &self.source)
            .unwrap()
    }
}

fn check_map(store: &impl HeapStore) -> Row {
    let (headers, _) = store.mutable_map_directory().unwrap();
    let [header] = headers.as_slice() else {
        panic!("expected one indexed Map");
    };
    assert_eq!(header.count, 1);
    let key = reference_key(Slot::integer(1)).unwrap();
    let row = store
        .mutable_map_by_key(
            Base {
                epoch: store.manifest().unwrap().epoch,
                header: *header,
            },
            key,
        )
        .unwrap()
        .expect("seed key stored in the indexed Map");
    assert_eq!(row.canonical_key, key);
    assert_eq!(row.order.scope, header.scope);
    assert_eq!(row.order.ordinal, 0);
    assert_eq!(row.key.as_integer(), Some(1));
    assert_eq!(row.value.as_integer(), Some(41));
    row
}

const TAG: u32 = 7;
const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 1,
    max_output_bytes: 1,
};

fn initialize(
    catalog: &Rc<NativeChildCatalog>,
    bootstrap: &AuthorizedCombinedScript<'_, '_>,
    retain_child: &AuthorizedCombinedScript<'_, '_>,
    observe: &AuthorizedCombinedScript<'_, '_>,
) -> Interp {
    let mut machine = Interp::new_native_child_delivery();
    machine.install_native_child_delivery_emit(TAG).unwrap();
    machine.initialize_native_child_history(&catalog).unwrap();
    for script in [bootstrap, retain_child] {
        let initialized = script
            .run_child_delivery(
                &mut machine,
                DeliveryLimits {
                    max_output_records: 0,
                    max_output_bytes: 0,
                    ..LIMITS
                },
                catalog.clone(),
            )
            .unwrap();
        assert_eq!(initialized.completion, DeliveryCompletion::Return);
        assert!(initialized.outputs.is_empty());
    }
    assert!(machine.is_publication_quiescent());

    let before_attach = observe
        .run_child_delivery(&mut machine, LIMITS, catalog.clone())
        .unwrap();
    let [output] = before_attach.outputs.as_slice() else {
        panic!("expected one private Map observation");
    };
    assert_eq!((output.tag, output.bytes.as_slice()), (TAG, &[41][..]));
    machine
}

fn committed_arena(store: &impl HeapStore, manifest: &StoreManifest) -> Vec<Vec<u8>> {
    let mut rows = vec![store.read_small_state().unwrap()];
    rows.extend(
        (0..slot_page_count(manifest.slot_count)).map(|page| store.read_slot_page(page).unwrap()),
    );
    rows.extend(
        (0..chunk_extent_count(manifest.chunk_len))
            .map(|ext| store.read_chunk_extent(ext).unwrap()),
    );
    rows.extend(
        (0..free_seg_count(manifest.free_len)).map(|seg| store.read_free_seg(seg).unwrap()),
    );
    rows
}

fn check_record_backed<S: HeapStore + 'static>(
    store: S,
    profile: PublicationProfile,
    signature: &Signature,
    catalog: Rc<NativeChildCatalog>,
    observe: &AuthorizedCombinedScript<'_, '_>,
    observe_child: &AuthorizedCombinedScript<'_, '_>,
) {
    let manifest = store.manifest().unwrap();
    assert_eq!(manifest.store_schema, STORE_SCHEMA_VERSION);
    assert_eq!(manifest.version, Version::current());
    let sections = store.small_section_hashes().unwrap();
    let arena = committed_arena(&store, &manifest);
    let predecessor = store.read_publication(profile).unwrap();
    let directory = store.mutable_map_directory().unwrap();
    assert_eq!(predecessor.frontier, 0);
    assert!(predecessor.pending.is_empty());
    let map_row = check_map(&store);

    let store = Rc::new(RefCell::new(store));
    let mut session =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    session
        .machine()
        .validate_native_child_history(&catalog)
        .unwrap();
    let dispatches = session.machine().dispatch_count();
    let refused = observe.run_child_delivery(session.machine_mut(), LIMITS, catalog.clone());
    assert!(
        matches!(
            refused,
            Err(DeliveryError::Admission(Halt::Refused(
                "delivery:attached-backing"
            )))
        ),
        "{refused:?}"
    );
    assert_eq!(session.machine().dispatch_count(), dispatches);
    drop(session);

    let store = Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("record lease survived"))
        .into_inner();
    assert_eq!(store.read_publication(profile).unwrap(), predecessor);
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.small_section_hashes().unwrap(), sections);
    assert_eq!(store.mutable_map_directory().unwrap(), directory);
    assert_eq!(check_map(&store), map_row);

    let store = Rc::new(RefCell::new(store));
    let mut restored =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    let machine = restored.machine();
    machine.validate_native_child_history(&catalog).unwrap();
    assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
    assert!(matches!(
        machine
            .snapshot_own_data_property(machine.native_child_snapshot_root().unwrap(), "integrationMap")
            .unwrap()
            .value,
        Payload::Reference(owner) if owner.0 == directory.0[0].owner
    ));
    let root = machine.native_child_snapshot_root().unwrap();
    let Payload::Reference(child) = machine
        .snapshot_own_data_property(root, "integrationChild")
        .unwrap()
        .value
    else {
        panic!("expected a retained child Compartment");
    };
    assert!(machine
        .native_child_snapshot_environment(child, 1)
        .is_some());
    assert!(machine.is_publication_quiescent());
    assert!(machine.slots().dirty_pages().is_empty());
    assert!(machine.chunks().dirty_extents().is_empty());
    let geometry = NativeCollectionGeometry::Trial;
    let limits = geometry.limits(LIMITS.fuel);
    assert!(manifest.slot_count <= limits.max_slots);
    assert!(manifest.chunk_len <= limits.max_chunk_bytes as u64);
    assert!(directory.0[0].count <= limits.max_rows);

    let refused = restored.run_indexed_collection_with_geometry(
        &*store.borrow(),
        predecessor.metadata.head,
        LIMITS,
        geometry,
    );
    assert!(
        matches!(refused, Err(StoreError::MachineNotQuiescent)),
        "expected the current shared-child collection refusal, got {refused:?}"
    );
    drop(restored);
    {
        let durable = store.borrow();
        assert_eq!(durable.read_publication(profile).unwrap(), predecessor);
        assert_eq!(durable.manifest().unwrap(), manifest);
        assert_eq!(durable.small_section_hashes().unwrap(), sections);
        assert_eq!(durable.mutable_map_directory().unwrap(), directory);
        assert_eq!(committed_arena(&*durable, &manifest), arena);
        assert_eq!(check_map(&*durable), map_row);
    }

    let mut later =
        resume_paired_indexed_publication_at(store, signature, &predecessor.metadata).unwrap();
    let outcome = later
        .run_indexed_child_delivery(
            observe_child,
            DeliveryLimits {
                max_output_bytes: 2,
                ..LIMITS
            },
            DeliveryControl::default(),
            catalog,
        )
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    let [output] = outcome.outputs.as_slice() else {
        panic!("expected one indexed child observation");
    };
    assert_eq!((output.tag, output.bytes.as_slice()), (TAG, &[41, 7][..]));
}

#[test]
fn shared_child_survives_the_indexed_collection_refusal() {
    let fixture: Value = serde_json::from_str(INPUTS).unwrap();
    let child_fixture: Value = serde_json::from_str(CHILD_INPUTS).unwrap();
    let mapped = Script::compile(
        MAPPED_SCRIPT_CONTEXT,
        child_fixture["mapped"]["homeProbe"].as_str().unwrap(),
    );
    let mut cold = ColdVerificationBudget::default();
    let catalog = Rc::new(
        NativeChildCatalog::new_combined_with_budget(
            &[ChildCatalogArtifact {
                wire: &mapped.wire,
                binding: mapped.binding(),
            }],
            &[ChildGrant {
                child: 1,
                artifact_id: mapped.id,
            }],
            &mut cold,
        )
        .unwrap(),
    );

    let root = |name| {
        let entry = &fixture[name];
        let script = Script::compile(TRUSTED_SCRIPT_CONTEXT, entry["source"].as_str().unwrap());
        assert_eq!(hex(&script.id), entry["artifact_sha256"].as_str().unwrap());
        script
    };
    let bootstrap = root("bootstrap");
    let observe = root("observe");
    let retain_child = Script::compile(
        TRUSTED_SCRIPT_CONTEXT,
        "globalThis.integrationChild = new Compartment({ __options__: true, globals: { home: 7 } });",
    );
    let observe_child = Script::compile(
        TRUSTED_SCRIPT_CONTEXT,
        "emit(new Uint8Array([integrationMap.get(1), integrationChild.evaluate('globalThis.home;')]));",
    );
    let mut profile = Sha256::new();
    profile.update(b"ironhorse:verified-indexed-child-baseline:v1\0");
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&Interp::boot_fingerprint());
    profile.update(&ironhorse_vm::cost_table::digest());
    profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
    profile.update(&TAG.to_be_bytes());
    profile.update(&LIMITS.fuel.to_be_bytes());
    profile.update(&(LIMITS.max_output_records as u64).to_be_bytes());
    profile.update(&(LIMITS.max_output_bytes as u64).to_be_bytes());
    profile.update(&catalog.digest());
    profile.update(&bootstrap.id);
    profile.update(&observe.id);
    profile.update(&retain_child.id);
    profile.update(&observe_child.id);
    let profile = profile.finalize();
    let bootstrap_artifact = cold.verify_combined_script(&bootstrap.wire).unwrap();
    let observe_artifact = cold.verify_combined_script(&observe.wire).unwrap();
    let retain_child_artifact = cold.verify_combined_script(&retain_child.wire).unwrap();
    let observe_child_artifact = cold.verify_combined_script(&observe_child.wire).unwrap();
    let bootstrap = bootstrap.authorize(&bootstrap_artifact);
    let observe = observe.authorize(&observe_artifact);
    let retain_child = retain_child.authorize(&retain_child_artifact);
    let observe_child = observe_child.authorize(&observe_child_artifact);

    let signature = collection_publication_signature(profile);
    let mut memory = MemoryStore::new_collection_publication();
    let machine = initialize(&catalog, &bootstrap, &retain_child, &observe);
    bootstrap_mutable_publication(machine, &signature, &mut memory, profile, b"").unwrap();
    check_record_backed(
        memory,
        profile,
        &signature,
        catalog.clone(),
        &observe,
        &observe_child,
    );

    let directory = common::TempDir::new("native-aot-indexed-child");
    let path = directory.join("history.sqlite");
    let mut store =
        SqliteHeapStore::create_reclaiming_collection_publication(&path, profile).unwrap();
    let machine = initialize(&catalog, &bootstrap, &retain_child, &observe);
    bootstrap_mutable_publication(machine, &signature, &mut store, profile, b"").unwrap();
    let manifest = store.manifest().unwrap();
    store.close().unwrap();
    let reopened = SqliteHeapStore::open_reclaiming_collection_publication(&path, profile).unwrap();
    assert_eq!(reopened.manifest().unwrap(), manifest);
    check_record_backed(
        reopened,
        profile,
        &signature,
        catalog,
        &observe,
        &observe_child,
    );
}
