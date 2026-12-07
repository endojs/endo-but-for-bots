//! Indexed point fixture with a mapped closure as the selected Map value.
use super::{
    authorize_roots, base_profile, bindings, ceilings, delivery_limits, edge, fresh_machine,
    indexed::report_reads, phase_transaction, publication_request, read_atom, report_publication,
    scale_seed::ScaleSeed, CHUNKS, FUNDED, TAG,
};
use ironhorse_snapshot::{
    format::Version,
    machine::{
        bootstrap_mutable_publication, checkpoint_publication_to_store,
        resume_paired_indexed_publication_at,
    },
    publication::PublicationProfile,
    store::{HeapStore, MemoryStore, STORE_SCHEMA_VERSION},
    store_sections::SmallSection,
    Signature,
};
use ironhorse_store_sqlite::{
    collection_publication_signature,
    trial_map::{TrialReadAccess, TrialReadCounts},
    SqliteHeapStore,
};
use ironhorse_vm::{
    aot::{
        AuthorizedCombinedScript, ColdVerificationBudget, NativeChildCatalog,
        VerifiedCombinedScript,
    },
    sha256::hex,
    value::SLOTS_PER_PAGE,
    DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp, Payload,
};
use std::{cell::RefCell, fs, path::Path, rc::Rc};

#[path = "closure/pruning.rs"]
mod pruning;
#[path = "closure/staged_live.rs"]
mod staged_live;

pub(super) use pruning::{Maintenance, MaintenanceAtoms};
pub(super) use staged_live::{physical_publication_id, StagedLive};

const DRIVERS: [&str; 5] = [
    "closureSeed",
    "closureObserve",
    "closureCold",
    "closureFill62",
    "closureFill64",
];
const DOMAIN: &str = "IH-AOT-NATIVE-COMBINED-M6P1-CLOSURE-1";
const OBJECT_DOMAIN: &str = "IH-AOT-NATIVE-COMBINED-M6P1-CLOSURE-OBJECT-1";
const OBJECT_DRIVERS: [&str; 2] = ["closureObjectFill62", "closureObjectFill64"];
// An object filler has an instance and one own property. Allow room for
// both slots per entry plus the boot, closure and publication objects.
const OBJECT_SLOTS: u32 = 3_000_000;
// Include the first refused Array-filled batch in the small-state boundary fixture.
const ARRAY_SCALE_MAX: u32 = 40_320;
// One admission and one unit per first mark and per live Map entry in this geometry.
const GC_GEOMETRY: ironhorse_vm::NativeCollectionGeometry =
    ironhorse_vm::NativeCollectionGeometry::Large;
const GC_LIMITS: ironhorse_vm::NativeCollectionLimits = GC_GEOMETRY.limits(0);
const GC_BUDGET: u64 = 1 + GC_LIMITS.max_slots as u64 + GC_LIMITS.max_rows as u64;
const GC_INPUT: &[u8] = b"IH-AOT-CLOSURE-COLLECT-LARGE-1";
const POINT_ENCODING: &[u8] = b"IH-MAP-POINT-1";
pub(super) const END: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Indexed,
    Projected,
    OwnerProof,
    Collect,
    Pruning,
    StagedLive,
}

impl Mode {
    pub(super) fn parse(name: &str) -> Option<Self> {
        match name {
            "indexed-closure" => Some(Self::Indexed),
            "projected-closure" => Some(Self::Projected),
            "proof-closure" => Some(Self::OwnerProof),
            "collect-closure" => Some(Self::Collect),
            "pruning-closure" => Some(Self::Pruning),
            "staged-live-closure" => Some(Self::StagedLive),
            _ => None,
        }
    }

    pub(super) fn end(self) -> usize {
        match self {
            Self::Pruning => pruning::END,
            Self::StagedLive => staged_live::END,
            Self::Collect => END + 1,
            Self::Indexed | Self::Projected | Self::OwnerProof => END,
        }
    }
}

pub(super) struct Run<'a> {
    pub db: &'a Path,
    pub directory: &'a Path,
    pub trust: &'a str,
    pub object_trust: Option<&'a str>,
    pub mode: Mode,
    pub maintenance: Option<(Maintenance<'a>, &'a MaintenanceAtoms)>,
    pub live: Option<StagedLive<'a>>,
    pub size: u32,
    pub begin: usize,
    pub end: usize,
}

pub(super) fn run<'w>(
    options: Run<'_>,
    remaining: &mut usize,
    mut budget: ColdVerificationBudget,
    catalog: Rc<NativeChildCatalog>,
    child: &VerifiedCombinedScript<'w>,
    combined: &[AuthorizedCombinedScript<'_, 'w>],
) {
    let Run {
        db,
        directory,
        trust,
        object_trust,
        mode,
        maintenance,
        live,
        size,
        begin,
        end,
    } = options;
    let array_proof = mode == Mode::OwnerProof;
    let array_projection = matches!(mode, Mode::Projected | Mode::OwnerProof);
    let collection_first = mode == Mode::Collect;
    assert!(
        matches!(size, 2 | 1024 | 1_000_000)
            || live.is_some_and(|options| options.admits_physical_size(size))
            || (array_projection
                && object_trust.is_some()
                && (64..=ARRAY_SCALE_MAX).contains(&size)
                && size.is_multiple_of(64)),
        "unsupported closure point size {size}"
    );
    let wires: Vec<_> = DRIVERS
        .iter()
        .map(|name| read_atom(&directory.join(format!("{name}.aot")), remaining))
        .collect();
    let sources = bindings(
        &directory.join("indexed-closure-bindings.bin"),
        trust,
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
    let authorized = authorize_roots(&verified, &sources);
    let object_wires: Vec<_> = object_trust
        .map(|_| {
            OBJECT_DRIVERS
                .map(|name| read_atom(&directory.join(format!("{name}.aot")), remaining))
                .into()
        })
        .unwrap_or_default();
    let object_verified: Vec<_> = object_wires
        .iter()
        .zip(OBJECT_DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let object_sources = object_trust.map(|trust| {
        bindings(
            &directory.join("indexed-closure-object-bindings.bin"),
            trust,
            &object_wires,
        )
    });
    let object_authorized = object_sources
        .as_ref()
        .map(|sources| authorize_roots(&object_verified, sources));
    let (domain, fill_drivers) = if let Some(objects) = &object_authorized {
        (OBJECT_DOMAIN, objects.as_slice())
    } else {
        (DOMAIN, &authorized[3..])
    };
    let fill = ScaleSeed::new(size as usize, &fill_drivers[0], &fill_drivers[1]);
    if mode == Mode::Pruning {
        assert!(object_trust.is_some());
        pruning::run(
            pruning::Run {
                db,
                maintenance: maintenance.expect("pruning bindings required"),
                size,
                begin,
                end,
                catalog,
                child,
                seed: &authorized[0],
                fill,
            },
            budget,
        );
        return;
    }
    if mode == Mode::StagedLive {
        assert!(object_trust.is_some());
        staged_live::run(
            staged_live::Run {
                db,
                directory,
                options: live.expect("staged live bindings required"),
                size,
                begin,
                end,
                catalog,
                child,
                seed: &authorized[0],
                fill,
                settle: &combined[2],
            },
            remaining,
            budget,
        );
        return;
    }
    let mut profile = base_profile(domain, &catalog);
    if array_proof {
        profile.update(b"M4AP");
    } else if array_projection {
        profile.update(b"M4A1");
    }
    if collection_first {
        assert!(
            object_trust.is_some(),
            "collection control requires object-valued Map"
        );
        profile.update(GC_INPUT);
        profile.update(&GC_BUDGET.to_be_bytes());
        profile.update(&GC_LIMITS.max_slots.to_be_bytes());
        profile.update(&GC_LIMITS.max_rows.to_be_bytes());
        profile.update(&(GC_LIMITS.max_chunk_bytes as u64).to_be_bytes());
    }
    profile.update(POINT_ENCODING);
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&size.to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    for script in &authorized {
        profile.update(script.verified().artifact_id());
    }
    if object_trust.is_some() {
        profile.update(&OBJECT_SLOTS.to_be_bytes());
    }
    fill.bind(&mut profile);
    let profile = profile.finalize();
    println!("closure profile size={size} digest={}", hex(&profile));
    let history = History {
        profile,
        signature: if array_proof {
            ironhorse_store_sqlite::array_owner_proof_publication_signature(profile)
        } else if array_projection {
            ironhorse_store_sqlite::array_publication_signature(profile)
        } else {
            collection_publication_signature(profile)
        },
        catalog,
        child,
        seed: &authorized[0],
        observe: &authorized[1],
        fill,
        size,
        objects: object_trust.is_some(),
        collection_first,
    };
    println!(
        "closure artifact eager={} bytes={}",
        DRIVERS[2],
        wires[2].len()
    );
    if db == Path::new(":memory:") {
        assert_eq!(begin, 0);
        assert!(!array_projection, "M4A1 measures the native SQLite layout");
        let store = Rc::new(RefCell::new(MemoryStore::new_collection_publication()));
        if collection_first && end > 0 {
            history.bootstrap(&mut *store.borrow_mut());
            history.collect(store.clone(), None);
            history.execute(store, None, false, 1, end, |_, _, _| {});
        } else {
            history.execute(store, None, true, begin, end, |_, _, _| {});
        }
        return;
    }
    let create = begin == 0 && !db.exists();
    let store = match (array_proof, array_projection, create) {
        (true, _, true) => SqliteHeapStore::create_array_owner_proof_publication(db, profile),
        (true, _, false) => SqliteHeapStore::open_array_owner_proof_publication(db, profile),
        (false, true, true) => SqliteHeapStore::create_array_publication(db, profile),
        (false, true, false) => SqliteHeapStore::open_array_publication(db, profile),
        (false, false, true) => {
            SqliteHeapStore::create_reclaiming_collection_publication(db, profile)
        }
        (false, false, false) => {
            SqliteHeapStore::open_reclaiming_collection_publication(db, profile)
        }
    }
    .unwrap_or_else(|error| panic!("open indexed closure frontier {begin}: {error:?}"));
    let store = Rc::new(RefCell::new(store));
    let (begin, create) = if collection_first && begin == 0 && end > 0 {
        if create {
            history.bootstrap(&mut *store.borrow_mut());
        }
        // GC legitimately visits every live row. Collect aggregate counts without
        // allocating a detailed trace for millions of reads.
        history.collect(store.clone(), Some(SqliteHeapStore::trial_read_counts));
        (1, false)
    } else {
        (begin, create)
    };
    let opened = store.borrow().trial_read_counts();
    store.borrow().start_trial_read_trace();
    let mut totals = Accesses::default();
    let mut bitmaps = object_trust.map(|_| ReadBitmaps::new());
    let witness = history.execute(
        store.clone(),
        Some(SqliteHeapStore::trial_read_counts),
        create,
        begin,
        end,
        |stage, frontier, witness| {
            let store = store.borrow();
            let access = store.take_trial_read_trace();
            if array_proof && stage == "attach" {
                let counts = store.trial_read_counts().array;
                println!(
                    "closure Array attach directory_queries={} header_rows={} item_rows={} proof_rows={} summary_rows={} summary_bytes={}",
                    counts.directory_queries - opened.array.directory_queries,
                    counts.header_rows - opened.array.header_rows,
                    counts.item_rows - opened.array.item_rows,
                    counts.proof_rows - opened.array.proof_rows,
                    counts.proof_summary_rows - opened.array.proof_summary_rows,
                    counts.proof_summary_bytes - opened.array.proof_summary_bytes,
                );
            }
            report_array_transfer(stage, frontier, &access);
            if let Some(bitmaps) = &mut bitmaps {
                bitmaps.record(&access);
                if array_proof && stage == "validate-point" && begin == 0 && end == 1 {
                    bitmaps.write_phase(db, "0-1-before-publish");
                }
            }
            let access = witness.accesses(&access);
            access.report_phase(stage, frontier);
            totals.add(&access);
            store.start_trial_read_trace();
        },
    );
    let store = Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("indexed closure record lease survived session"))
        .into_inner();
    let closing = store.trial_read_counts();
    let release = store.take_trial_read_trace();
    report_array_transfer("release", end, &release);
    if array_proof {
        super::export_fixture_arrays(&store, db);
    }
    store.close().expect("close indexed closure publication");
    if let Some(mut bitmaps) = bitmaps {
        bitmaps.record(&release);
        bitmaps.write(db, begin, end);
    }
    let release = witness.accesses(&release);
    release.report_phase("release", end);
    totals.add(&release);
    report_reads("close", end, opened, closing);
    println!(
        "closure slot metadata frontier={end} projection_rows={} patch_records={} sql_full_scan_steps={}",
        closing.slot_projection_rows - opened.slot_projection_rows,
        closing.slot_patch_records - opened.slot_patch_records,
        closing.full_scan_steps - opened.full_scan_steps,
    );
    witness.report_trace(end, totals);
}

fn report_array_transfer(stage: &str, frontier: usize, events: &[TrialReadAccess]) {
    let mut reads = 0;
    let mut total = 0;
    for event in events {
        if let TrialReadAccess::SmallSection { id, bytes } = *event {
            if id == SmallSection::Arrays.id() {
                reads += 1;
                total += bytes;
            }
        }
    }
    println!("closure ARRY stage={stage} frontier={frontier} reads={reads} bytes={total}");
}

struct ReadBitmaps {
    slots: Vec<u8>,
    pages: Vec<u8>,
}

impl ReadBitmaps {
    fn new() -> Self {
        let slots = OBJECT_SLOTS.div_ceil(8) as usize;
        let pages = OBJECT_SLOTS.div_ceil(SLOTS_PER_PAGE).div_ceil(8) as usize;
        Self {
            slots: vec![0; slots],
            pages: vec![0; pages],
        }
    }

    fn record(&mut self, accesses: &[TrialReadAccess]) {
        for access in accesses {
            let (bitmap, index) = match *access {
                TrialReadAccess::SlotRecord { index, .. } => (&mut self.slots, index),
                TrialReadAccess::SlotPage { page, .. } => (&mut self.pages, page),
                _ => continue,
            };
            bitmap[(index / 8) as usize] |= 1 << (index % 8);
        }
    }

    fn write(&self, db: &Path, begin: usize, end: usize) {
        self.write_phase(db, &format!("{begin}-{end}"));
    }

    fn write_phase(&self, db: &Path, phase: &str) {
        fs::write(db.with_extension(format!("{phase}.reads")), &self.slots)
            .expect("write object point slot read witness");
        fs::write(db.with_extension(format!("{phase}.pages")), &self.pages)
            .expect("write object point page read witness");
    }
}

#[derive(Clone, Copy)]
struct PointWitness {
    map: u32,
    selected: u32,
    cold: u32,
    cold_property: u32,
}

#[derive(Default)]
struct Accesses {
    selected_rows: usize,
    cold_rows: usize,
    other_rows: usize,
    selected_records: usize,
    cold_owner_records: usize,
    cold_property_records: usize,
    cold_pages: usize,
}

impl Accesses {
    fn add(&mut self, phase: &Self) {
        self.selected_rows += phase.selected_rows;
        self.cold_rows += phase.cold_rows;
        self.other_rows += phase.other_rows;
        self.selected_records += phase.selected_records;
        self.cold_owner_records += phase.cold_owner_records;
        self.cold_property_records += phase.cold_property_records;
        self.cold_pages += phase.cold_pages;
    }

    fn report_phase(&self, stage: &str, frontier: usize) {
        println!(
            "closure phase stage={stage} frontier={frontier} selected_rows={} cold_rows={} other_rows={} selected_records={} cold_owner_records={} cold_property_records={} cold_pages={}",
            self.selected_rows, self.cold_rows, self.other_rows, self.selected_records,
            self.cold_owner_records, self.cold_property_records, self.cold_pages,
        );
    }
}

impl PointWitness {
    fn from_transaction(bytes: &[u8]) -> Self {
        let mut fields = bytes
            .strip_prefix(POINT_ENCODING)
            .expect("indexed closure point transaction")
            .chunks_exact(4);
        let mut next = || u32::from_be_bytes(fields.next().unwrap().try_into().unwrap());
        Self {
            map: next(),
            selected: next(),
            cold: next(),
            cold_property: next(),
        }
    }

    fn transaction(self, machine: &Interp, child: &VerifiedCombinedScript<'_>) -> Vec<u8> {
        self.transaction_at(machine, child, 1)
    }

    fn transaction_at(
        self,
        machine: &Interp,
        child: &VerifiedCombinedScript<'_>,
        phase: usize,
    ) -> Vec<u8> {
        let root = machine.native_child_snapshot_root().unwrap();
        let saved = edge(machine, root, "saved");
        assert_eq!(self.map, edge(machine, root, "kept").0);
        assert_eq!(self.selected, edge(machine, saved, "incAlias").0);
        let mut transaction = POINT_ENCODING.to_vec();
        for field in [self.map, self.selected, self.cold, self.cold_property] {
            transaction.extend_from_slice(&field.to_be_bytes());
        }
        transaction.extend_from_slice(&phase_transaction(machine, child, phase, "fulfill"));
        transaction
    }

    fn accesses(self, trace: &[TrialReadAccess]) -> Accesses {
        self.accesses_at(trace, 0)
    }

    fn accesses_at(self, trace: &[TrialReadAccess], first_ordinal: u64) -> Accesses {
        let mut result = Accesses::default();
        for access in trace {
            match *access {
                TrialReadAccess::MutableRow { owner, ordinal, .. }
                    if owner == self.map && ordinal == first_ordinal =>
                {
                    result.selected_rows += 1;
                }
                TrialReadAccess::MutableRow { owner, ordinal, .. }
                    if owner == self.map && ordinal == first_ordinal + 1 =>
                {
                    result.cold_rows += 1;
                }
                TrialReadAccess::MutableRow { .. } => result.other_rows += 1,
                TrialReadAccess::SlotRecord { index, .. } if index == self.selected => {
                    result.selected_records += 1;
                }
                TrialReadAccess::SlotRecord { index, .. } if index == self.cold => {
                    result.cold_owner_records += 1;
                }
                TrialReadAccess::SlotRecord { index, .. } if index == self.cold_property => {
                    result.cold_property_records += 1;
                }
                TrialReadAccess::SlotPage { page, .. }
                    if page == self.cold / SLOTS_PER_PAGE
                        || page == self.cold_property / SLOTS_PER_PAGE =>
                {
                    result.cold_pages += 1;
                }
                _ => {}
            }
        }
        result
    }

    fn report_trace(self, frontier: usize, totals: Accesses) {
        let Accesses {
            selected_rows,
            cold_rows,
            other_rows,
            selected_records,
            cold_owner_records,
            cold_property_records,
            cold_pages,
        } = totals;
        let cold_records = cold_owner_records + cold_property_records;
        println!(
            "closure trace frontier={frontier} map={} selected={} cold={} cold_property={} selected_rows={selected_rows} cold_rows={cold_rows} other_rows={other_rows} selected_records={selected_records} cold_records={cold_records} cold_pages={cold_pages}",
            self.map, self.selected, self.cold, self.cold_property,
        );
        assert_eq!(cold_rows, 0);
        assert_eq!(other_rows, 0);
    }
}

struct History<'a, 'v, 'w> {
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    child: &'a VerifiedCombinedScript<'w>,
    seed: &'a AuthorizedCombinedScript<'v, 'w>,
    observe: &'a AuthorizedCombinedScript<'v, 'w>,
    fill: ScaleSeed<'a, 'v, 'w>,
    size: u32,
    objects: bool,
    collection_first: bool,
}

impl History<'_, '_, '_> {
    fn ceilings(&self, machine: &mut Interp) {
        if self.objects {
            machine.set_slot_ceiling(OBJECT_SLOTS).unwrap();
            machine.set_chunk_ceiling(CHUNKS).unwrap();
        } else {
            ceilings(machine);
        }
    }

    fn bootstrap(&self, store: &mut dyn HeapStore) {
        let mut machine = fresh_machine(&self.catalog);
        self.ceilings(&mut machine);
        let quiet = |fuel| DeliveryLimits {
            max_output_records: 0,
            max_output_bytes: 0,
            ..delivery_limits(fuel)
        };
        let result =
            self.seed
                .run_child_delivery(&mut machine, quiet(FUNDED), self.catalog.clone());
        let result = result.expect("run private closure point seed");
        assert_eq!(result.completion, DeliveryCompletion::Return);
        assert!(result.outputs.is_empty());
        self.fill.run(&mut machine, self.catalog.clone());
        self.bootstrap_filled(store, machine, self.size);
    }

    fn bootstrap_filled(&self, store: &mut dyn HeapStore, machine: Interp, size: u32) {
        assert!(machine.is_publication_quiescent());
        let root = machine.native_child_snapshot_root().unwrap();
        let map = edge(&machine, root, "kept");
        let collections = machine.collections_rows();
        let collection = collections
            .iter()
            .find(|collection| collection.owner == map.0)
            .unwrap();
        assert_eq!(collection.entry_count(), size as usize);
        let mut entries = collection.entries();
        let (selected_key, selected) = entries.next().unwrap();
        let (cold_key, cold) = entries.next().unwrap();
        drop(entries);
        assert_eq!(selected_key.value, Payload::Integer(1));
        assert_eq!(cold_key.value, Payload::Integer(2));
        let (Payload::Reference(selected), Payload::Reference(cold)) = (selected.value, cold.value)
        else {
            panic!("selected and cold Map values must be references");
        };
        assert_eq!(
            machine
                .snapshot_own_data_property(cold, "unrelated")
                .unwrap()
                .value,
            Payload::Integer(99)
        );
        let cold_property = machine.slots().get(cold).next;
        assert_eq!(
            machine.slots().get(cold_property).value,
            Payload::Integer(99)
        );
        let witness = PointWitness {
            map: map.0,
            selected: selected.0,
            cold: cold.0,
            cold_property: cold_property.0,
        };
        let transaction = witness.transaction(&machine, self.child);
        bootstrap_mutable_publication(machine, &self.signature, store, self.profile, &transaction)
            .unwrap_or_else(|error| panic!("bootstrap closure point size {size}: {error:?}"));
    }

    fn collect<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        counts: Option<fn(&S) -> TrialReadCounts>,
    ) {
        let before = store.borrow().read_publication(self.profile).unwrap();
        assert_eq!(before.frontier, 0);
        let base = store.borrow().manifest().unwrap();
        let witness = PointWitness::from_transaction(&before.transaction);
        let mut session =
            resume_paired_indexed_publication_at(store.clone(), &self.signature, &before.metadata)
                .expect("attach indexed closure before collection");
        assert_eq!(
            witness.transaction(session.machine(), self.child),
            before.transaction
        );
        let start = counts.map(|count| count(&store.borrow()));
        let collection = session
            .run_indexed_child_collection_with_geometry(
                &*store.borrow(),
                before.head,
                delivery_limits(GC_BUDGET),
                GC_GEOMETRY,
                &self.catalog,
            )
            .expect("stage indexed child collection")
            .expect("collect indexed child");
        assert!(collection.outputs.is_empty());
        assert_eq!(collection.dispatched, 0);
        if let (Some(start), Some(count)) = (start, counts) {
            let finish = count(&store.borrow());
            report_reads("collect", 1, start, finish);
            assert_eq!(finish.rows - start.rows, u64::from(self.size));
        }
        assert_eq!(store.borrow().manifest().unwrap(), base);
        let operation = super::digest(GC_INPUT);
        let deliveries = [("closureCollect", &operation, &collection)];
        let transaction = witness.transaction(session.machine(), self.child);
        let request = publication_request(&before, self.profile, 1, &deliveries, transaction);
        session.set_cranks(1);
        let mut durable = store.borrow_mut();
        checkpoint_publication_to_store(&mut session, &self.signature, &mut *durable, &request)
            .expect("publish indexed child collection");
        let after = durable.read_publication(self.profile).unwrap();
        report_publication(&*durable, &before, &after, &request, 1, &deliveries);
        let committed = durable.manifest().unwrap();
        assert_eq!(committed.collections, base.collections + 1);
        assert_eq!(committed.slot_count, base.slot_count);
        assert_eq!(committed.cranks, 1);
        println!(
            "closure collected size={} collections={} slots={} live={} free={} chunks={}",
            self.size,
            committed.collections,
            committed.slot_count,
            committed.slot_live,
            committed.free_len,
            committed.chunk_len
        );
    }

    fn execute<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        counts: Option<fn(&S) -> TrialReadCounts>,
        create: bool,
        begin: usize,
        end: usize,
        mut trace: impl FnMut(&str, usize, PointWitness),
    ) -> PointWitness {
        if create {
            self.bootstrap(&mut *store.borrow_mut());
        }
        let measure = || counts.map(|counts| counts(&*store.borrow()));
        let start = measure();
        let metadata = store
            .borrow()
            .read_publication_metadata(self.profile)
            .unwrap();
        assert_eq!(metadata.frontier, begin as u64);
        let witness = PointWitness::from_transaction(&metadata.transaction);
        trace("before-attach", begin, witness);
        let mut session =
            resume_paired_indexed_publication_at(store.clone(), &self.signature, &metadata)
                .unwrap_or_else(|error| {
                    panic!("attach indexed closure frontier {begin}: {error:?}")
                });
        trace("attach", begin, witness);
        if let (Some(start), Some(end)) = (start, measure()) {
            report_reads("attach", begin, start, end);
        }
        let machine = session.machine_mut();
        machine
            .validate_native_child_history(&self.catalog)
            .unwrap();
        assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
        assert_eq!(
            witness.transaction(machine, self.child),
            metadata.transaction
        );
        self.ceilings(machine);
        trace("validate-attach", begin, witness);
        println!("validated combined frontier={begin}");
        for frontier in begin + 1..=end {
            let start = measure();
            #[cfg(feature = "publication-test-hooks")]
            if let Some(fuel) = std::env::var_os("IH_CLOSURE_REFUSAL_FUEL") {
                let fuel = fuel.to_str().unwrap().parse().unwrap();
                let result = session
                    .run_indexed_child_delivery(
                        self.observe,
                        delivery_limits(fuel),
                        DeliveryControl::default(),
                        self.catalog.clone(),
                    )
                    .expect("store fault in fuel control");
                let Err(ironhorse_vm::DeliveryError::Fuel {
                    attempted_raw: Some(raw),
                    attempted_whole: Some(whole),
                    last_settled_raw: settled,
                }) = result
                else {
                    panic!("expected a fuel refusal");
                };
                assert!(settled < raw && fuel < whole);
                trace("fuel-refusal", frontier, witness);
                println!("closure fuel refusal budget={fuel} attempted_raw={raw} attempted_whole={whole} settled={settled}");
                // The harness discards this session before any checkpoint.
                std::process::exit(83);
            }
            let outcome = session
                .run_indexed_child_delivery(
                    self.observe,
                    delivery_limits(FUNDED),
                    DeliveryControl::default(),
                    self.catalog.clone(),
                )
                .expect("indexed store fault during closure observation")
                .expect("run indexed closure observation");
            trace("map", frontier, witness);
            if let (Some(start), Some(end)) = (start, measure()) {
                report_reads("map", frontier, start, end);
                assert_eq!(end.key_reads - start.key_reads, 1);
                assert_eq!(end.rows - start.rows, 1);
            }
            let [output] = outcome.outputs.as_slice() else {
                panic!("expected one indexed closure observation");
            };
            let count = u8::try_from(frontier + 1 - usize::from(self.collection_first)).unwrap();
            assert_eq!(output.bytes, [count, count, 0, 7, 1]);
            let transaction = witness.transaction(session.machine(), self.child);
            trace("validate-point", frontier, witness);
            let deliveries = [(DRIVERS[1], self.observe.verified().artifact_id(), &outcome)];
            {
                let mut store = store.borrow_mut();
                let before = store.read_publication(self.profile).unwrap();
                let request =
                    publication_request(&before, self.profile, frontier, &deliveries, transaction);
                session.set_cranks(frontier as u64);
                #[cfg(feature = "publication-test-hooks")]
                super::install_commit_exit_hook();
                checkpoint_publication_to_store(
                    &mut session,
                    &self.signature,
                    &mut *store,
                    &request,
                )
                .expect("publish indexed closure point");
                let after = store.read_publication(self.profile).unwrap();
                report_publication(&*store, &before, &after, &request, frontier, &deliveries);
            }
            trace("publish", frontier, witness);
        }
        witness
    }
}
