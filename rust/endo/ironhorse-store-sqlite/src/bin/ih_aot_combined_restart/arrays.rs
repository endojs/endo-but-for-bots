//! Resident and indexed controls for a retained sparse Array across publications.
use super::{
    authorize_roots, base_profile, bindings, ceilings, delivery_limits, edge, fresh_machine,
    publication_request, read_atom, report_publication, FUNDED, TAG,
};
use ironhorse_snapshot::{
    format::Version,
    machine::{
        begin_publication_store_session, bootstrap_mutable_publication,
        checkpoint_publication_to_store, resume_paired_indexed_publication_at,
        resume_publication_at,
    },
    publication::PublicationProfile,
    store::{HeapStore, MemoryStore, StoredArrayPoint, STORE_SCHEMA_VERSION},
    Signature,
};
use ironhorse_store_sqlite::{
    array_owner_proof_publication_signature, array_publication_signature,
    collection_publication_signature,
    trial_map::{TrialReadAccess, TrialReadCounts},
    SqliteHeapStore,
};
use ironhorse_vm::{
    aot::{AuthorizedCombinedScript, ColdVerificationBudget, NativeChildCatalog},
    sha256::hex,
    value::SLOTS_PER_PAGE,
    DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp, Payload, SlotIndex,
};
use std::{cell::RefCell, path::Path, rc::Rc};

const DRIVERS: [&str; 6] = [
    "arraySeed",
    "arrayObserve",
    "arrayTail",
    "arrayEdit",
    "arrayTruncate",
    "arrayGrow",
];
const INPUTS: [usize; 9] = [1, 2, 3, 1, 4, 1, 5, 2, 1];
const WITNESS: &[u8] = b"IH-ARRAY-WITNESS-1";
pub(super) const END: usize = INPUTS.len();

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Resident,
    Indexed,
    Projection,
    OwnerProof,
}

impl Layout {
    pub(super) fn parse(mode: &str) -> Option<Self> {
        match mode {
            "resident-arrays" => Some(Self::Resident),
            "indexed-arrays" => Some(Self::Indexed),
            "projection-arrays" => Some(Self::Projection),
            "proof-arrays" => Some(Self::OwnerProof),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Resident => "resident",
            Self::Indexed => "indexed",
            Self::Projection => "projection",
            Self::OwnerProof => "owner-proof",
        }
    }
}

pub(super) struct Run<'a> {
    pub db: &'a Path,
    pub directory: &'a Path,
    pub trust: &'a str,
    pub layout: Layout,
    pub probe: bool,
    pub begin: usize,
    pub end: usize,
}

pub(super) fn run(
    options: Run<'_>,
    remaining: &mut usize,
    mut budget: ColdVerificationBudget,
    catalog: Rc<NativeChildCatalog>,
) {
    let wires: Vec<_> = DRIVERS
        .iter()
        .map(|name| read_atom(&options.directory.join(format!("{name}.aot")), remaining))
        .collect();
    let sources = bindings(
        &options.directory.join("indexed-array-bindings.bin"),
        options.trust,
        &wires,
    );
    let verified: Vec<_> = wires
        .iter()
        .zip(DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let drivers = authorize_roots(&verified, &sources);
    let domain = format!("IH-AOT-ARRAY-{}", options.layout.name());
    let mut profile = base_profile(&domain, &catalog);
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    for driver in &drivers {
        profile.update(driver.verified().artifact_id());
    }
    let profile = profile.finalize();
    let signature = match options.layout {
        Layout::Resident => Signature::new(format!("{domain}/{}", hex(&profile))),
        Layout::Indexed => collection_publication_signature(profile),
        Layout::Projection => array_publication_signature(profile),
        Layout::OwnerProof => array_owner_proof_publication_signature(profile),
    };
    let history = History {
        drivers: &drivers,
        profile,
        signature,
        catalog,
        layout: options.layout,
    };
    println!(
        "array profile layout={} schema={STORE_SCHEMA_VERSION} container={} digest={}",
        options.layout.name(),
        Version::current().format_version,
        hex(&profile),
    );
    if options.db == Path::new(":memory:") {
        assert_eq!(options.begin, 0);
        let store = match options.layout {
            Layout::Resident => MemoryStore::default(),
            Layout::Indexed => MemoryStore::new_collection_publication(),
            Layout::Projection | Layout::OwnerProof => {
                panic!("Array projection fixture requires SQLite")
            }
        };
        history.execute(store, true, options.begin, options.end, |_, _, _, _| {});
        return;
    }
    let create = options.begin == 0 && !options.db.exists();
    let store = match (options.layout, create) {
        (Layout::Resident, _) => SqliteHeapStore::open_publication(options.db, profile),
        (Layout::Indexed, true) => {
            SqliteHeapStore::create_reclaiming_collection_publication(options.db, profile)
        }
        (Layout::Indexed, false) => {
            SqliteHeapStore::open_reclaiming_collection_publication(options.db, profile)
        }
        (Layout::Projection, true) => {
            SqliteHeapStore::create_array_publication(options.db, profile)
        }
        (Layout::Projection, false) => SqliteHeapStore::open_array_publication(options.db, profile),
        (Layout::OwnerProof, true) => {
            SqliteHeapStore::create_array_owner_proof_publication(options.db, profile)
        }
        (Layout::OwnerProof, false) => {
            SqliteHeapStore::open_array_owner_proof_publication(options.db, profile)
        }
    }
    .unwrap_or_else(|error| panic!("open {} Array history: {error:?}", options.layout.name()));
    let mut previous = store.trial_read_counts();
    store.start_trial_read_trace();
    let store = history.execute(
        store,
        create,
        options.begin,
        options.end,
        |store, stage, frontier, witness| {
            let next = store.trial_read_counts();
            witness.report(
                stage,
                frontier,
                previous,
                next,
                &store.take_trial_read_trace(),
            );
            if matches!(options.layout, Layout::OwnerProof) {
                println!(
                    "array proof stage={stage} frontier={frontier} queries={} rows={} bytes={} summary_rows={} summary_bytes={}",
                    next.array.proof_queries - previous.array.proof_queries,
                    next.array.proof_rows - previous.array.proof_rows,
                    next.array.proof_bytes - previous.array.proof_bytes,
                    next.array.proof_summary_rows - previous.array.proof_summary_rows,
                    next.array.proof_summary_bytes - previous.array.proof_summary_bytes,
                );
            }
            previous = next;
            store.start_trial_read_trace();
        },
    );
    if options.probe && matches!(options.layout, Layout::Projection | Layout::OwnerProof) {
        let metadata = store.read_publication_metadata(profile).unwrap();
        let witness = ArrayWitness::decode(&metadata.transaction);
        witness.report_projection(&store, options.end);
        if matches!(options.layout, Layout::OwnerProof) {
            super::export_fixture_arrays(&store, options.db);
        }
    }
    store.close().expect("close Array history");
}

#[derive(Clone, Copy)]
struct ArrayWitness {
    owner: SlotIndex,
    selected: SlotIndex,
    cold: SlotIndex,
    cold_property: SlotIndex,
}

impl ArrayWitness {
    fn seed(machine: &Interp) -> Self {
        let root = machine.native_child_snapshot_root().unwrap();
        let owner = edge(machine, root, "sparse");
        let selected = edge(machine, root, "selected");
        let arrays = machine.arrays_rows();
        let row = arrays.iter().find(|row| row.owner == owner.0).unwrap();
        assert_eq!(row.length, 8);
        let mut items = row.items();
        let (0, first) = items.next().unwrap() else {
            panic!("expected Array item 0")
        };
        let (4, alias) = items.next().unwrap() else {
            panic!("expected Array item 4")
        };
        let (6, tail) = items.next().unwrap() else {
            panic!("expected Array item 6")
        };
        assert!(items.next().is_none());
        assert_eq!(first.value, Payload::Reference(selected));
        assert_eq!(alias.value, Payload::Reference(selected));
        let Payload::Reference(cold) = tail.value else {
            panic!("cold Array item lacks a stored object reference")
        };
        let cold_property = machine.slots().get(cold).next;
        assert_eq!(
            machine.slots().get(cold_property).value,
            Payload::Integer(99)
        );
        Self {
            owner,
            selected,
            cold,
            cold_property,
        }
    }

    fn decode(bytes: &[u8]) -> Self {
        let bytes = bytes.strip_prefix(WITNESS).expect("sparse Array witness");
        assert_eq!(bytes.len(), 16);
        let mut fields = bytes.chunks_exact(4);
        let mut next = || {
            SlotIndex(u32::from_be_bytes(
                fields.next().unwrap().try_into().unwrap(),
            ))
        };
        Self {
            owner: next(),
            selected: next(),
            cold: next(),
            cold_property: next(),
        }
    }

    fn encode(self) -> Vec<u8> {
        let mut bytes = WITNESS.to_vec();
        for field in [self.owner, self.selected, self.cold, self.cold_property] {
            bytes.extend_from_slice(&field.0.to_be_bytes());
        }
        bytes
    }

    fn validate(self, machine: &Interp) {
        let root = machine.native_child_snapshot_root().unwrap();
        assert_eq!(self.owner, edge(machine, root, "sparse"));
        assert_eq!(self.selected, edge(machine, root, "selected"));
    }

    fn report(
        self,
        stage: &str,
        frontier: usize,
        before: TrialReadCounts,
        after: TrialReadCounts,
        trace: &[TrialReadAccess],
    ) {
        let mut owner_reads = 0;
        let mut property_reads = 0;
        let mut cold_pages = 0;
        let mut array_bytes = 0;
        for read in trace {
            match *read {
                TrialReadAccess::SmallSection { id: 6, bytes } => array_bytes += bytes,
                TrialReadAccess::SlotRecord { index, .. } if index == self.cold.0 => {
                    owner_reads += 1
                }
                TrialReadAccess::SlotRecord { index, .. } if index == self.cold_property.0 => {
                    property_reads += 1
                }
                TrialReadAccess::SlotPage { page, .. }
                    if page == self.cold.0 / SLOTS_PER_PAGE
                        || page == self.cold_property.0 / SLOTS_PER_PAGE =>
                {
                    cold_pages += 1
                }
                _ => {}
            }
        }
        println!(
            "array phase stage={stage} frontier={frontier} owner={} selected={} cold={} cold_property={} cold_owner_records={owner_reads} cold_property_records={property_reads} cold_pages={cold_pages} array_bytes={array_bytes} slot_records={} slot_pages={} logical_bytes={} array_header_rows={} array_reference_rows={} array_item_rows={} array_projection_bytes={} array_directory_queries={} array_scalar_queries={} array_owner_queries={} array_aggregate_queries={} array_aggregate_items={} array_vm_steps={} array_full_scan_steps={}",
            self.owner.0,
            self.selected.0,
            self.cold.0,
            self.cold_property.0,
            after.slot_records - before.slot_records,
            after.slot_pages - before.slot_pages,
            after.logical_bytes - before.logical_bytes,
            after.array.header_rows - before.array.header_rows,
            after.array.reference_rows - before.array.reference_rows,
            after.array.item_rows - before.array.item_rows,
            after.array.logical_bytes - before.array.logical_bytes,
            after.array.directory_queries - before.array.directory_queries,
            after.array.scalar_queries - before.array.scalar_queries,
            after.array.owner_queries - before.array.owner_queries,
            after.array.aggregate_queries - before.array.aggregate_queries,
            after.array.aggregate_items - before.array.aggregate_items,
            after.array.vm_steps - before.array.vm_steps,
            after.array.full_scan_steps - before.array.full_scan_steps,
        );
    }

    fn report_projection(self, store: &dyn HeapStore, frontier: usize) {
        let header = store
            .indexed_array_header(self.owner.0)
            .expect("read Array header")
            .expect("published sparse Array header");
        assert_eq!(header.owner, self.owner.0);
        assert!(store.indexed_array_header(0).unwrap().is_none());
        assert_eq!(
            store.indexed_array_point(0, 0).unwrap(),
            StoredArrayPoint::AbsentOwner
        );
        println!(
            "array projection frontier={frontier} owner={} length={} items={} attributed={}",
            header.owner, header.length, header.item_count, header.attributed_count,
        );
        for index in [0, 1, 2, 4, 6, 7, 8] {
            let point = store
                .indexed_array_point(self.owner.0, index)
                .expect("read selected Array item");
            let (kind, target) = match point {
                StoredArrayPoint::Hole => ("hole", 0),
                StoredArrayPoint::OutsideLength => ("outside", 0),
                StoredArrayPoint::Present(slot) => {
                    let Payload::Reference(target) = slot.value else {
                        panic!("expected projected Array reference");
                    };
                    ("reference", target.0)
                }
                StoredArrayPoint::AbsentOwner => panic!("projected Array owner disappeared"),
            };
            println!("array point frontier={frontier} index={index} kind={kind} target={target}");
        }
    }
}

struct History<'a, 'v, 'w> {
    drivers: &'a [AuthorizedCombinedScript<'v, 'w>],
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    layout: Layout,
}

impl History<'_, '_, '_> {
    fn seed(&self) -> (Interp, ArrayWitness) {
        let mut machine = fresh_machine(&self.catalog);
        let outcome = self.drivers[0]
            .run_child_delivery(
                &mut machine,
                DeliveryLimits {
                    max_output_records: 0,
                    max_output_bytes: 0,
                    ..delivery_limits(FUNDED)
                },
                self.catalog.clone(),
            )
            .expect("private sparse Array initializer");
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        assert!(outcome.outputs.is_empty());
        let witness = ArrayWitness::seed(&machine);
        (machine, witness)
    }

    fn execute<S: HeapStore + 'static>(
        &self,
        store: S,
        create: bool,
        begin: usize,
        end: usize,
        mut trace: impl FnMut(&S, &str, usize, ArrayWitness),
    ) -> S {
        let store = Rc::new(RefCell::new(store));
        if create {
            let (machine, witness) = self.seed();
            let transaction = witness.encode();
            let mut store = store.borrow_mut();
            match self.layout {
                Layout::Resident => {
                    begin_publication_store_session(
                        machine,
                        &self.signature,
                        &mut *store,
                        self.profile,
                        &transaction,
                    )
                    .unwrap_or_else(|(_, error)| panic!("bootstrap resident Array: {error:?}"));
                }
                Layout::Indexed | Layout::Projection | Layout::OwnerProof => {
                    bootstrap_mutable_publication(
                        machine,
                        &self.signature,
                        &mut *store,
                        self.profile,
                        &transaction,
                    )
                    .expect("bootstrap indexed Array");
                }
            }
        }
        let metadata = store
            .borrow()
            .read_publication_metadata(self.profile)
            .unwrap();
        assert_eq!(metadata.frontier, begin as u64);
        let witness = ArrayWitness::decode(&metadata.transaction);
        trace(&*store.borrow(), "before-attach", begin, witness);
        let mut session = match self.layout {
            Layout::Resident => resume_publication_at(&*store.borrow(), &self.signature, &metadata),
            Layout::Indexed | Layout::Projection | Layout::OwnerProof => {
                resume_paired_indexed_publication_at(store.clone(), &self.signature, &metadata)
            }
        }
        .unwrap_or_else(|error| panic!("attach Array frontier {begin}: {error:?}"));
        trace(&*store.borrow(), "attach", begin, witness);
        let machine = session.machine_mut();
        machine
            .validate_native_child_history(&self.catalog)
            .unwrap();
        assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
        witness.validate(machine);
        ceilings(machine);
        trace(&*store.borrow(), "validate-attach", begin, witness);
        println!("validated combined frontier={begin}");
        for (index, &driver) in INPUTS.iter().enumerate().take(end).skip(begin) {
            let frontier = index + 1;
            let script = &self.drivers[driver];
            let limits = delivery_limits(FUNDED);
            let outcome = match self.layout {
                Layout::Resident => {
                    script.run_child_delivery(session.machine_mut(), limits, self.catalog.clone())
                }
                Layout::Indexed | Layout::Projection | Layout::OwnerProof => session
                    .run_indexed_child_delivery(
                        script,
                        limits,
                        DeliveryControl::default(),
                        self.catalog.clone(),
                    )
                    .unwrap_or_else(|error| panic!("indexed Array store fault: {error:?}")),
            }
            .unwrap_or_else(|error| {
                panic!(
                    "deliver {} at frontier {frontier}: {error:?}",
                    DRIVERS[driver]
                )
            });
            trace(&*store.borrow(), "delivery", frontier, witness);
            witness.validate(session.machine());
            let delivered = [(DRIVERS[driver], script.verified().artifact_id(), &outcome)];
            {
                let mut store = store.borrow_mut();
                let before = store.read_publication(self.profile).unwrap();
                let request = publication_request(
                    &before,
                    self.profile,
                    frontier,
                    &delivered,
                    witness.encode(),
                );
                trace(&*store, "validate-delivery", frontier, witness);
                session.set_cranks(frontier as u64);
                checkpoint_publication_to_store(
                    &mut session,
                    &self.signature,
                    &mut *store,
                    &request,
                )
                .expect("publish sparse Array");
                trace(&*store, "publish", frontier, witness);
                let after = store.read_publication(self.profile).unwrap();
                report_publication(&*store, &before, &after, &request, frontier, &delivered);
                trace(&*store, "validate-publish", frontier, witness);
            }
        }
        drop(session);
        trace(&*store.borrow(), "release", end, witness);
        Rc::try_unwrap(store)
            .unwrap_or_else(|_| panic!("Array record lease survived session"))
            .into_inner()
    }
}
