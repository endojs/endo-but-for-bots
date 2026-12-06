//! Verified shared-child collection and reopen on record-backed publications.
#![forbid(unsafe_code)]

mod common;

use std::{cell::RefCell, rc::Rc};

use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::{
    machine::{
        bootstrap_mutable_publication, checkpoint_publication_to_store,
        resume_paired_indexed_publication_at, StoreSession,
    },
    publication::{Effect, PublicationProfile, PublicationRequest, Reconciliation},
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
    ChunkOffset, DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits,
    DeliveryOutput, Halt, Interp, NativeCollectionGeometry, Payload, Slot, SlotIndex,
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
        let metadata = compiled_combined_metadata(&code, &symbols).unwrap_or_else(|error| {
            panic!("{error:?} compiling {}", String::from_utf16_lossy(&source))
        });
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

fn check_map(store: &impl HeapStore) -> [Row; 2] {
    let (headers, _) = store.mutable_map_directory().unwrap();
    let [header] = headers.as_slice() else {
        panic!("expected one indexed Map");
    };
    assert_eq!(header.count, 2);
    let base = Base {
        epoch: store.manifest().unwrap().epoch,
        header: *header,
    };
    let rows = [1, 2].map(|number| {
        let key = reference_key(Slot::integer(number)).unwrap();
        let row = store
            .mutable_map_by_key(base, key)
            .unwrap()
            .expect("seed key stored in the indexed Map");
        assert_eq!(row.canonical_key, key);
        assert_eq!(row.order.scope, header.scope);
        assert_eq!(row.order.ordinal, (number - 1) as u64);
        assert_eq!(row.key.as_integer(), Some(number));
        row
    });
    assert_eq!(rows[0].value.as_integer(), Some(41));
    rows
}

const WEAK_STATE: &str = r#"
    "use strict";
    (function () {
    const registry = new FinalizationRegistry(held => {
        globalThis.cleanup += held;
        emit(new Uint8Array([held, globalThis.home]));
        Promise.resolve().then(() => emit(new Uint8Array([111, globalThis.home])));
    });
    globalThis.cleanup = 0;
    const dead = new Uint8Array(16384);
    const live = new Uint8Array([17, 19, 23]);
    const overlap = new Uint8Array(live.buffer, 1, 2);
    registry.register(dead, 11);
    registry.register(live, 13);
    return { registry, live, overlap, liveRef: new WeakRef(live), deadRef: new WeakRef(dead) };
    })();
"#;
const OBSERVE_CHILD: &str = r#"
    const closure = integrationMap.get(2);
    const state = integrationState;
    emit(new Uint8Array([
        integrationMap.get(1), integrationChild.evaluate('globalThis.home;'),
        closure === integrationPromise.shared.home, closure(), state.liveRef.deref() === state.live,
        state.deadRef.deref() === undefined, integrationChild.evaluate('globalThis.cleanup;')
    ]));
    emit(state.live);
    emit(state.overlap);
    state.overlap.set(new Uint8Array([31]), 1);
    emit(state.live);
    integrationPromise.result.then(() => emit(new Uint8Array([
        integrationPromise.shared.read(), integrationPromise.isolated.read()
    ])));
    integrationPromise.fulfill(5);
    integrationPromise.finish();
"#;
const COLLECTION_FUEL: u64 = 3_382;
const NO_FUEL: DeliveryLimits = DeliveryLimits {
    fuel: 0,
    max_output_records: 0,
    max_output_bytes: 0,
};
const COLLECTION_LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: COLLECTION_FUEL,
    max_output_records: 0,
    max_output_bytes: 0,
};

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

fn home_values(machine: &Interp, child: SlotIndex) -> (i32, i32) {
    let root = machine.native_child_snapshot_root().unwrap();
    let child_global = machine.native_child_snapshot_environment(child, 1).unwrap();
    let home = |global| {
        machine
            .snapshot_own_data_property(global, "home")
            .unwrap()
            .as_integer()
            .unwrap()
    };
    (home(root), home(child_global))
}

fn backing_chunk(machine: &Interp, target: u32) -> (u32, u32) {
    let (_, _, buffer, _, _) = machine
        .typed_arrays_snapshot()
        .into_iter()
        .find(|row| row.0 == target)
        .expect("registered target is a typed array");
    let (_, offset, _, _, _) = machine
        .array_buffers_snapshot()
        .into_iter()
        .find(|row| row.0 == buffer)
        .expect("typed array has a backing buffer");
    (buffer, offset)
}

fn input_digest(input: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(input);
    hash.finalize()
}

fn publish_input(
    store: &RefCell<impl HeapStore>,
    session: &mut StoreSession,
    signature: &Signature,
    profile: PublicationProfile,
    ordinal: u8,
    input: &[u8],
    outputs: &[DeliveryOutput],
) {
    let predecessor = store.borrow().read_publication_metadata(profile).unwrap();
    assert_eq!(predecessor.frontier + 1, u64::from(ordinal));
    let request = PublicationRequest {
        expected: predecessor.head,
        profile,
        id: [ordinal; 16],
        input_count: 1,
        input_digest: input_digest(input),
        effects: outputs
            .iter()
            .map(|output| Effect {
                tag: output.tag,
                bytes: output.bytes.clone(),
            })
            .collect(),
        transaction: input.to_vec(),
    };
    session.set_cranks(u64::from(ordinal));
    checkpoint_publication_to_store(session, signature, &mut *store.borrow_mut(), &request)
        .unwrap();
    let committed = store.borrow().read_publication(profile).unwrap();
    assert_eq!(
        committed.reconcile(&request, true),
        Reconciliation::Committed
    );
    assert_eq!(committed.frontier, u64::from(ordinal));
}

trait CollectionFixtureStore: HeapStore {
    fn body_read_counts(&self) -> Option<[u64; 4]>;
}

impl CollectionFixtureStore for MemoryStore {
    fn body_read_counts(&self) -> Option<[u64; 4]> {
        None
    }
}

impl CollectionFixtureStore for SqliteHeapStore {
    fn body_read_counts(&self) -> Option<[u64; 4]> {
        let counts = self.trial_read_counts();
        Some([
            counts.rows,
            counts.slot_records,
            counts.slot_pages,
            counts.chunk_extents,
        ])
    }
}

fn check_record_backed<S: CollectionFixtureStore + 'static>(
    store: S,
    profile: PublicationProfile,
    signature: &Signature,
    catalog: Rc<NativeChildCatalog>,
    observe: &AuthorizedCombinedScript<'_, '_>,
    observe_child: &AuthorizedCombinedScript<'_, '_>,
    reopen: impl Fn(S) -> S,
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
    let registries = machine.finalization_registries_snapshot();
    let [registry] = registries.as_slice() else {
        panic!("expected one registry before collection");
    };
    let [dead, live] = registry.cells.as_slice() else {
        panic!("expected two registrations");
    };
    let dead_target = dead.target;
    let live_target = live.target;
    assert_ne!(dead_target, u32::MAX);
    assert_ne!(live_target, u32::MAX);
    assert_ne!(dead_target, live_target);
    let (dead_buffer, dead_offset) = backing_chunk(machine, dead_target);
    let (live_buffer, old_live_offset) = backing_chunk(machine, live_target);
    assert!(dead_offset < old_live_offset);
    assert!(!registry.changed);
    assert_eq!(machine.promise_cluster_snapshot().async_instances.len(), 1);
    assert!(machine.is_publication_quiescent());
    assert!(machine.slots().dirty_pages().is_empty());
    assert!(machine.chunks().dirty_extents().is_empty());
    let geometry = NativeCollectionGeometry::Trial;
    let limits = geometry.limits(COLLECTION_FUEL);
    assert!(manifest.slot_count <= limits.max_slots);
    assert!(manifest.chunk_len <= limits.max_chunk_bytes as u64);
    assert!(directory.0[0].count <= limits.max_rows);

    let wrong_catalog = NativeChildCatalog::new_combined_with_budget(
        &[],
        &[],
        &mut ColdVerificationBudget::default(),
    )
    .unwrap();
    let dispatches = restored.machine().dispatch_count();
    let body_reads = store.borrow().body_read_counts();
    let refused = restored
        .run_indexed_child_collection_with_geometry(
            &*store.borrow(),
            predecessor.head,
            NO_FUEL,
            geometry,
            &wrong_catalog,
        )
        .unwrap();
    assert_eq!(
        refused,
        Err(DeliveryError::UnchangedAdmission(Halt::Refused(
            "delivery:child-history"
        )))
    );

    assert_eq!(restored.machine().dispatch_count(), dispatches);
    assert_eq!(store.borrow().body_read_counts(), body_reads);

    let refused = restored.run_indexed_collection_with_geometry(
        &*store.borrow(),
        predecessor.metadata.head,
        NO_FUEL,
        geometry,
    );
    assert!(
        matches!(refused, Err(StoreError::MachineNotQuiescent)),
        "expected unqualified shared-child collection refusal, got {refused:?}"
    );
    assert_eq!(restored.machine().dispatch_count(), dispatches);
    assert_eq!(store.borrow().body_read_counts(), body_reads);
    drop(restored);
    let assert_predecessor = |durable: &S| {
        assert_eq!(durable.read_publication(profile).unwrap(), predecessor);
        assert_eq!(durable.manifest().unwrap(), manifest);
        assert_eq!(durable.small_section_hashes().unwrap(), sections);
        assert_eq!(durable.mutable_map_directory().unwrap(), directory);
        assert_eq!(committed_arena(durable, &manifest), arena);
        assert_eq!(check_map(durable), map_row);
    };
    assert_predecessor(&store.borrow());

    let mut dirty =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    let outcome = dirty
        .run_indexed_child_delivery(observe, LIMITS, DeliveryControl::default(), catalog.clone())
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert!(dirty.machine().is_publication_quiescent());
    assert!(!dirty.machine().slots().dirty_pages().is_empty());
    let dispatches = dirty.machine().dispatch_count();
    let body_reads = store.borrow().body_read_counts();
    assert_eq!(
        dirty.run_indexed_child_collection_with_geometry(
            &*store.borrow(),
            predecessor.head,
            NO_FUEL,
            geometry,
            &catalog,
        ),
        Err(StoreError::MachineNotQuiescent)
    );
    assert_eq!(dirty.machine().dispatch_count(), dispatches);
    assert_eq!(store.borrow().body_read_counts(), body_reads);
    drop(dirty);
    assert_predecessor(&store.borrow());

    // Stage a well-funded collection without publishing. Its owned state is
    // the oracle for the exact collection once the backing has reopened.
    let mut warm =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    let sufficient = warm
        .run_indexed_child_collection_with_geometry(
            &*store.borrow(),
            predecessor.head,
            DeliveryLimits {
                fuel: LIMITS.fuel,
                ..COLLECTION_LIMITS
            },
            geometry,
            &catalog,
        )
        .unwrap()
        .unwrap();
    assert_eq!(sufficient.receipt.remaining, LIMITS.fuel - COLLECTION_FUEL);
    let warm_home = home_values(warm.machine(), child);
    assert_eq!(warm_home, (90, 7));
    let warm_promises = warm.machine().promise_cluster_snapshot();
    let warm_weak_refs = warm.machine().weak_refs_snapshot();
    let warm_registry = warm.machine().finalization_registries_snapshot();
    let warm_views = warm.machine().typed_arrays_snapshot();
    let warm_buffers = warm.machine().array_buffers_snapshot();
    let warm_offset = backing_chunk(warm.machine(), live_target).1;
    let warm_bytes = warm
        .machine()
        .chunks()
        .slice(ChunkOffset(warm_offset), 3)
        .to_vec();
    assert_eq!(warm_bytes, [17, 19, 23]);
    let warm_chunk_len = warm.machine().chunks().byte_size() as u64;
    drop(warm);
    assert_predecessor(&store.borrow());

    let mut short =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    let outcome = short
        .run_indexed_child_collection_with_geometry(
            &*store.borrow(),
            predecessor.head,
            DeliveryLimits {
                fuel: COLLECTION_FUEL - 1,
                ..COLLECTION_LIMITS
            },
            geometry,
            &catalog,
        )
        .unwrap();
    assert_eq!(
        outcome,
        Err(DeliveryError::Fuel {
            attempted_raw: Some(COLLECTION_FUEL << 16),
            attempted_whole: Some(COLLECTION_FUEL),
            last_settled_raw: (COLLECTION_FUEL - 1) << 16,
        })
    );
    drop(short);
    assert_predecessor(&store.borrow());
    let store = Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("refused collection record lease survived"))
        .into_inner();
    let store = reopen(store);
    assert_predecessor(&store);
    let store = Rc::new(RefCell::new(store));

    let mut collection =
        resume_paired_indexed_publication_at(store.clone(), signature, &predecessor.metadata)
            .unwrap();
    let dispatches = collection.machine().dispatch_count();
    let before_reads = store.borrow().body_read_counts();
    let outcome = collection
        .run_indexed_child_collection_with_geometry(
            &*store.borrow(),
            predecessor.head,
            COLLECTION_LIMITS,
            geometry,
            &catalog,
        )
        .unwrap()
        .unwrap();
    if let (Some([before_rows, ..]), Some([after_rows, ..])) =
        (before_reads, store.borrow().body_read_counts())
    {
        assert!(after_rows > before_rows);
    }
    assert_eq!(outcome.completion, sufficient.completion);
    assert_eq!(outcome.receipt.raw, sufficient.receipt.raw);
    assert_eq!(outcome.receipt.whole, sufficient.receipt.whole);
    assert_eq!(outcome.dispatched, sufficient.dispatched);
    assert_eq!(outcome.outputs, sufficient.outputs);
    assert_eq!(outcome.gross_raw, sufficient.gross_raw);
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.receipt.whole, COLLECTION_FUEL);
    assert_eq!(outcome.receipt.raw, COLLECTION_FUEL << 16);
    assert_eq!(outcome.receipt.remaining, 0);
    assert_eq!(outcome.gross_raw, u128::from(outcome.receipt.raw));
    assert_eq!(outcome.dispatched, 0);
    assert_eq!(collection.machine().dispatch_count(), dispatches);
    assert!(outcome.outputs.is_empty());
    assert_eq!(
        store.borrow().read_publication(profile).unwrap(),
        predecessor
    );
    assert_eq!(store.borrow().manifest().unwrap(), manifest);

    publish_input(
        &store,
        &mut collection,
        signature,
        profile,
        1,
        b"shared-child collection",
        &outcome.outputs,
    );
    drop(collection);
    let store = Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("collection record lease survived"))
        .into_inner();
    let collected = store.read_publication(profile).unwrap();
    let compacted = store.manifest().unwrap();
    assert_eq!(collected.frontier, 1);
    assert!(collected.pending.is_empty());
    assert_eq!(compacted.collections, manifest.collections + 1);
    assert_eq!(compacted.cranks, manifest.cranks + 1);
    assert_eq!(compacted.chunk_len, warm_chunk_len);
    assert!(compacted.chunk_len < manifest.chunk_len);

    let compacted_sections = store.small_section_hashes().unwrap();
    let compacted_arena = committed_arena(&store, &compacted);
    let compacted_directory = store.mutable_map_directory().unwrap();
    let store = reopen(store);
    assert_eq!(store.read_publication(profile).unwrap(), collected);
    assert_eq!(store.manifest().unwrap(), compacted);
    assert_eq!(check_map(&store), map_row);
    let store = Rc::new(RefCell::new(store));
    let mut later =
        resume_paired_indexed_publication_at(store.clone(), signature, &collected.metadata)
            .unwrap();
    let dispatches = later.machine().dispatch_count();
    let body_reads = store.borrow().body_read_counts();
    let stale = later.run_indexed_child_collection_with_geometry(
        &*store.borrow(),
        predecessor.head,
        NO_FUEL,
        geometry,
        &catalog,
    );
    assert!(
        matches!(stale, Err(StoreError::BaselineMismatch { .. })),
        "{stale:?}"
    );
    assert_eq!(later.machine().dispatch_count(), dispatches);
    assert_eq!(store.borrow().body_read_counts(), body_reads);
    assert_eq!(store.borrow().read_publication(profile).unwrap(), collected);
    assert_eq!(store.borrow().manifest().unwrap(), compacted);
    assert_eq!(
        store.borrow().small_section_hashes().unwrap(),
        compacted_sections
    );
    assert_eq!(
        committed_arena(&*store.borrow(), &compacted),
        compacted_arena
    );
    assert_eq!(
        store.borrow().mutable_map_directory().unwrap(),
        compacted_directory
    );
    assert_eq!(check_map(&*store.borrow()), map_row);
    let machine = later.machine();
    machine.validate_native_child_history(&catalog).unwrap();
    assert!(machine
        .native_child_snapshot_environment(child, 1)
        .is_some());
    assert_eq!(machine.promise_cluster_snapshot().async_instances.len(), 1);
    let registries = machine.finalization_registries_snapshot();
    assert_eq!(home_values(machine, child), warm_home);
    assert_eq!(machine.promise_cluster_snapshot(), warm_promises);
    assert_eq!(machine.weak_refs_snapshot(), warm_weak_refs);
    assert_eq!(registries, warm_registry);
    assert_eq!(machine.typed_arrays_snapshot(), warm_views);
    assert_eq!(machine.array_buffers_snapshot(), warm_buffers);
    let [registry] = registries.as_slice() else {
        panic!("expected one registry after reopen");
    };
    let [dead, live] = registry.cells.as_slice() else {
        panic!("expected two registrations after reopen");
    };
    assert!(registry.changed);
    assert_eq!(dead.target, u32::MAX);
    assert_eq!(dead.holdings.as_integer(), Some(11));
    assert_eq!(live.target, live_target);
    assert_eq!(live.holdings.as_integer(), Some(13));
    let (buffer, new_live_offset) = backing_chunk(machine, live_target);
    assert_eq!(buffer, live_buffer);
    assert_eq!(new_live_offset, warm_offset);
    assert_eq!(
        &*machine.chunks().slice(ChunkOffset(new_live_offset), 3),
        warm_bytes
    );
    assert!(new_live_offset < old_live_offset);
    assert!(machine
        .array_buffers_snapshot()
        .iter()
        .all(|row| row.0 != dead_buffer));

    let outcome = later
        .run_indexed_child_delivery(
            observe_child,
            DeliveryLimits {
                max_output_records: 10,
                max_output_bytes: 22,
                ..LIMITS
            },
            DeliveryControl::default(),
            catalog.clone(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    let [observation, payload, overlap, written, frame, finally, queued, continued, resolved, capture] =
        outcome.outputs.as_slice()
    else {
        panic!(
            "expected observations and resumed frame effects, got {:?}",
            outcome.outputs
        );
    };
    assert_eq!(
        (observation.tag, observation.bytes.as_slice()),
        (TAG, &[41, 7, 1, 7, 1, 1, 0][..])
    );
    assert_eq!(
        (payload.tag, payload.bytes.as_slice()),
        (TAG, &[17, 19, 23][..])
    );
    assert_eq!(
        (overlap.tag, overlap.bytes.as_slice()),
        (TAG, &[19, 23][..])
    );
    assert_eq!(
        (written.tag, written.bytes.as_slice()),
        (TAG, &[17, 19, 31][..])
    );
    assert_eq!((capture.tag, capture.bytes.as_slice()), (TAG, &[1, 0][..]));
    for (output, byte) in [frame, finally, queued, continued, resolved]
        .into_iter()
        .zip([11, 13, 14, 15, 21])
    {
        assert_eq!((output.tag, output.bytes.as_slice()), (TAG, &[byte][..]));
    }
    publish_input(
        &store,
        &mut later,
        signature,
        profile,
        2,
        b"resume child",
        &outcome.outputs,
    );

    let notify_limits = DeliveryLimits {
        max_output_records: 2,
        max_output_bytes: 4,
        ..LIMITS
    };
    let before_notify = store.borrow().read_publication(profile).unwrap();
    let pending = later.machine().finalization_registries_snapshot();
    let notify_manifest = store.borrow().manifest().unwrap();
    let dispatches = later.machine().dispatch_count();
    let body_reads = store.borrow().body_read_counts();
    let refused = later
        .run_indexed_child_notification(NO_FUEL, DeliveryControl::default(), Rc::new(wrong_catalog))
        .unwrap();
    assert_eq!(
        refused,
        Err(DeliveryError::UnchangedAdmission(Halt::Refused(
            "delivery:child-history"
        )))
    );
    let refused = later.run_indexed_notification(NO_FUEL, DeliveryControl::default());
    assert!(
        matches!(
            refused,
            Ok(Err(DeliveryError::Admission(Halt::Refused(
                "delivery:not-quiescent-standalone"
            ))))
        ),
        "{refused:?}"
    );
    assert_eq!(later.machine().dispatch_count(), dispatches);
    assert_eq!(store.borrow().body_read_counts(), body_reads);
    assert_eq!(
        store.borrow().read_publication(profile).unwrap(),
        before_notify
    );
    assert_eq!(store.borrow().manifest().unwrap(), notify_manifest);
    assert_eq!(later.machine().finalization_registries_snapshot(), pending);
    let outcome = later
        .run_indexed_child_notification(notify_limits, DeliveryControl::default(), catalog.clone())
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    let [callback, job] = outcome.outputs.as_slice() else {
        panic!("expected one child cleanup callback and its queued job");
    };
    assert_eq!(
        (callback.tag, callback.bytes.as_slice()),
        (TAG, &[11, 7][..])
    );
    assert_eq!((job.tag, job.bytes.as_slice()), (TAG, &[111, 7][..]));
    publish_input(
        &store,
        &mut later,
        signature,
        profile,
        3,
        b"notify child",
        &outcome.outputs,
    );
    drop(later);

    let store = Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("notification record lease survived"))
        .into_inner();
    let notified = store.read_publication(profile).unwrap();
    assert_eq!(notified.frontier, 3);
    let store = Rc::new(RefCell::new(reopen(store)));
    assert_eq!(store.borrow().read_publication(profile).unwrap(), notified);
    let mut reopened =
        resume_paired_indexed_publication_at(store, signature, &notified.metadata).unwrap();
    let outcome = reopened
        .run_indexed_child_notification(COLLECTION_LIMITS, DeliveryControl::default(), catalog)
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert!(outcome.outputs.is_empty());
}

#[test]
fn shared_child_survives_indexed_collection_and_reopen() {
    let fixture: Value = serde_json::from_str(INPUTS).unwrap();
    let child_fixture: Value = serde_json::from_str(CHILD_INPUTS).unwrap();
    let mapped = Script::compile(
        MAPPED_SCRIPT_CONTEXT,
        child_fixture["mapped"]["homeProbe"].as_str().unwrap(),
    );
    let weak_state = Script::compile(MAPPED_SCRIPT_CONTEXT, WEAK_STATE);
    // Reuse the release fixture's verified async body, including its second
    // suspension in the finally block.
    let suspension_source = child_fixture["mapped"]["child"].as_str().unwrap();
    let suspension = Script::compile(MAPPED_SCRIPT_CONTEXT, suspension_source);
    let cleanup = Script::compile(MAPPED_SCRIPT_CONTEXT, "globalThis.cleanup;");
    let mut cold = ColdVerificationBudget::default();
    let scripts = [&mapped, &weak_state, &cleanup, &suspension];
    let catalog = Rc::new(
        NativeChildCatalog::new_combined_with_budget(
            &scripts.map(|script| ChildCatalogArtifact {
                wire: &script.wire,
                binding: script.binding(),
            }),
            &scripts.map(|script| ChildGrant {
                child: 1,
                artifact_id: script.id,
            }),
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
        &format!(
            "globalThis.home = 90; globalThis.integrationChild = new Compartment({{ __options__: true, globals: {{ home: 7, emit }} }}); globalThis.integrationState = integrationChild.evaluate({}); globalThis.integrationPromise = integrationChild.evaluate({}); integrationMap.set(2, integrationPromise.shared.home);",
            serde_json::to_string(WEAK_STATE).unwrap(),
            serde_json::to_string(suspension_source).unwrap()
        ),
    );
    let observe_child = Script::compile(TRUSTED_SCRIPT_CONTEXT, OBSERVE_CHILD);
    for (script, expected) in [
        (
            &retain_child,
            "f7d3a7b82d0350c03adc9271d933d6177550ad4e5c0d3d972786c3073c096f3b",
        ),
        (
            &weak_state,
            "de3dc13128b51a52a5cdad36172be200d37bc8c38abe705d6dced387a4e9b956",
        ),
        (
            &cleanup,
            "a8ddaa5a2d6e573321987e17e37658efa8fca2349763f2c5a908a146d107db3f",
        ),
        (
            &suspension,
            "b0615ca8d1cdde5412c33da81afaff36f1e1be28b6c57b0ebf346faeb12fdcfd",
        ),
        (
            &mapped,
            "a214ef7f304c5d56acc6504558511151605251d2381d6252968ede7f230daad9",
        ),
        (
            &observe_child,
            "38ef12e8db0de05b12c7b12586e22a4c241ef8795f39ce58ef039c10efd6148e",
        ),
    ] {
        assert_eq!(hex(&script.id), expected);
    }
    let mut profile = Sha256::new();
    profile.update(b"ironhorse:verified-indexed-child-collection:v1\0");
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&Interp::boot_fingerprint());
    profile.update(&ironhorse_vm::cost_table::digest());
    profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
    profile.update(&TAG.to_be_bytes());
    profile.update(&LIMITS.fuel.to_be_bytes());
    profile.update(&COLLECTION_FUEL.to_be_bytes());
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
        |store| store,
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
        |store| {
            store.close().unwrap();
            SqliteHeapStore::open_reclaiming_collection_publication(&path, profile).unwrap()
        },
    );
}
