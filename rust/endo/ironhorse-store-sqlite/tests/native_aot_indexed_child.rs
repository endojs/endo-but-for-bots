//! Baseline for verified child delivery on a record-backed publication.
#![forbid(unsafe_code)]

mod common;

use std::{cell::RefCell, rc::Rc};

use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::{
    machine::{bootstrap_mutable_publication, resume_paired_indexed_publication_at},
    publication::PublicationProfile,
    store::{HeapStore, MemoryStore, StoreError},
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
    trial_map::successor::{reference_key, Base},
    DeliveryCompletion, DeliveryError, DeliveryLimits, Halt, Interp, Payload, Slot,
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

fn check_map(store: &impl HeapStore) {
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
    observe: &AuthorizedCombinedScript<'_, '_>,
) -> Interp {
    let mut machine = Interp::new_native_child_delivery();
    machine.install_native_child_delivery_emit(TAG).unwrap();
    machine.initialize_native_child_history(&catalog).unwrap();
    let initialized = bootstrap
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

fn check_record_backed_memory(
    mut store: MemoryStore,
    profile: PublicationProfile,
    catalog: Rc<NativeChildCatalog>,
    bootstrap: &AuthorizedCombinedScript<'_, '_>,
    observe: &AuthorizedCombinedScript<'_, '_>,
) {
    let signature = collection_publication_signature(profile);
    let machine = initialize(&catalog, bootstrap, observe);
    bootstrap_mutable_publication(machine, &signature, &mut store, profile, b"").unwrap();
    let manifest = store.manifest().unwrap();
    let sections = store.small_section_hashes().unwrap();
    let predecessor = store.read_publication(profile).unwrap();
    let directory = store.mutable_map_directory().unwrap();
    assert_eq!(predecessor.frontier, 0);
    assert!(predecessor.pending.is_empty());
    check_map(&store);

    let store = Rc::new(RefCell::new(store));
    let mut session =
        resume_paired_indexed_publication_at(store.clone(), &signature, &predecessor.metadata)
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
    check_map(&store);

    let store = Rc::new(RefCell::new(store));
    let restored =
        resume_paired_indexed_publication_at(store, &signature, &predecessor.metadata).unwrap();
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
}

#[test]
fn authorized_child_delivery_stops_at_the_indexed_backing_boundary() {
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
    let mut profile = Sha256::new();
    profile.update(b"ironhorse:verified-indexed-child-baseline:v1\0");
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
    let profile = profile.finalize();
    let bootstrap_artifact = cold.verify_combined_script(&bootstrap.wire).unwrap();
    let observe_artifact = cold.verify_combined_script(&observe.wire).unwrap();
    let bootstrap = bootstrap.authorize(&bootstrap_artifact);
    let observe = observe.authorize(&observe_artifact);

    check_record_backed_memory(
        MemoryStore::new_collection_publication(),
        profile,
        catalog.clone(),
        &bootstrap,
        &observe,
    );

    let directory = common::TempDir::new("native-aot-indexed-child");
    let path = directory.join("history.sqlite");
    let mut store =
        SqliteHeapStore::create_reclaiming_collection_publication(&path, profile).unwrap();
    let machine = initialize(&catalog, &bootstrap, &observe);
    let signature = collection_publication_signature(profile);
    let failed = bootstrap_mutable_publication(machine, &signature, &mut store, profile, b"");
    assert!(
        matches!(
            failed,
            Err(StoreError::Unsupported(
                "unexpected indexed publication envelope"
            ))
        ),
        "{failed:?}"
    );
    assert!(matches!(store.manifest(), Err(StoreError::Empty)));
    let counts = store.trial_read_counts();
    assert_eq!(
        (counts.header_rows, counts.key_reads, counts.rows),
        (0, 0, 0)
    );
    store.close().unwrap();
    let reopened = SqliteHeapStore::open_reclaiming_collection_publication(&path, profile);
    assert!(
        matches!(
            reopened,
            Err(StoreError::Unsupported(
                "incompatible indexed publication open mode"
            ))
        ),
        "{reopened:?}"
    );
}
