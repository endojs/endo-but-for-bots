//! Compiler-free trial on the collection-capable indexed history.
use super::{
    authorize_roots, base_profile, bindings, ceilings, delivery_limits, fresh_machine,
    phase_transaction, publication_request, read_atom, report_publication, DRIVERS, FUNDED, TAG,
};
use ironhorse_snapshot::{
    format::Version,
    machine::{
        bootstrap_mutable_publication, checkpoint_publication_to_store,
        resume_paired_indexed_publication_at, StoreSession,
    },
    publication::PublicationProfile,
    store::{HeapStore, MemoryStore, STORE_SCHEMA_VERSION},
    Signature,
};
use ironhorse_store_sqlite::{
    collection_publication_signature, trial_map::TrialReadCounts, SqliteHeapStore,
};
use ironhorse_vm::{
    aot::{
        AuthorizedCombinedScript, ColdVerificationBudget, NativeChildCatalog,
        VerifiedCombinedScript,
    },
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome, Interp,
};
use std::{cell::RefCell, path::Path, rc::Rc};

const MAP_DRIVERS: [&str; 3] = ["bootstrap", "mapObserve", "mapEdit"];
const DOMAIN: &str = "IH-AOT-NATIVE-COMBINED-M6P1-1";
pub(super) const END: usize = 9;

pub(super) struct Run<'a> {
    pub db: &'a Path,
    pub directory: &'a Path,
    pub trust: &'a str,
    pub branch: &'a str,
    pub begin: usize,
    pub end: usize,
    pub exact: Option<u64>,
}

pub(super) fn run(
    options: Run<'_>,
    remaining: &mut usize,
    mut budget: ColdVerificationBudget,
    catalog: Rc<NativeChildCatalog>,
    child: &VerifiedCombinedScript<'_>,
    drivers: &[AuthorizedCombinedScript<'_, '_>],
) {
    let Run {
        db,
        directory,
        trust,
        branch,
        begin,
        end,
        exact,
    } = options;
    let wires: Vec<_> = MAP_DRIVERS
        .iter()
        .map(|name| read_atom(&directory.join(format!("{name}.aot")), remaining))
        .collect();
    let sources = bindings(&directory.join("indexed-bindings.bin"), trust, &wires);
    let verified: Vec<_> = wires
        .iter()
        .zip(MAP_DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let map_drivers = authorize_roots(&verified, &sources);
    let mut profile = base_profile(DOMAIN, &catalog);
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    for driver in drivers.iter().chain(&map_drivers) {
        profile.update(driver.verified().artifact_id());
    }
    let profile = profile.finalize();
    let signature = collection_publication_signature(profile);
    let history = History {
        profile,
        signature,
        catalog,
        child,
        drivers,
        map_drivers: &map_drivers,
        branch,
    };
    if db == Path::new(":memory:") {
        assert_eq!(begin, 0);
        let store = Rc::new(RefCell::new(MemoryStore::new_collection_publication()));
        history.execute(store, None, begin, end, exact, true);
    } else {
        let store = if begin == 0 {
            SqliteHeapStore::create_reclaiming_collection_publication(db, profile)
        } else {
            SqliteHeapStore::open_reclaiming_collection_publication(db, profile)
        }
        .unwrap_or_else(|error| panic!("open indexed frontier {begin}: {error:?}"));
        let opened = store.trial_read_counts();
        let store = Rc::new(RefCell::new(store));
        history.execute(
            store.clone(),
            Some(SqliteHeapStore::trial_read_counts),
            begin,
            end,
            exact,
            false,
        );
        let store = Rc::try_unwrap(store)
            .unwrap_or_else(|_| panic!("indexed record lease survived session"))
            .into_inner();
        let closing = store.trial_read_counts();
        store.close().expect("close indexed publication");
        report_reads("close", end, opened, closing);
    }
}

struct History<'a, 'v, 'w> {
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    child: &'a VerifiedCombinedScript<'w>,
    drivers: &'a [AuthorizedCombinedScript<'v, 'w>],
    map_drivers: &'a [AuthorizedCombinedScript<'v, 'w>],
    branch: &'a str,
}

impl History<'_, '_, '_> {
    fn bootstrap(&self, store: &mut dyn HeapStore) {
        let mut machine = fresh_machine(&self.catalog);
        let initialized = self.map_drivers[0]
            .run_child_delivery(
                &mut machine,
                DeliveryLimits {
                    max_output_records: 0,
                    max_output_bytes: 0,
                    ..delivery_limits(FUNDED)
                },
                self.catalog.clone(),
            )
            .expect("run private indexed initializer");
        assert_eq!(initialized.completion, DeliveryCompletion::Return);
        assert!(initialized.outputs.is_empty());
        assert!(machine.is_publication_quiescent());
        bootstrap_mutable_publication(machine, &self.signature, store, self.profile, b"")
            .expect("bootstrap indexed Map");
    }

    fn attach<S: HeapStore + 'static>(
        &self,
        store: &Rc<RefCell<S>>,
        counts: Option<fn(&S) -> TrialReadCounts>,
        frontier: usize,
    ) -> StoreSession {
        let start = measure(store, counts);
        let metadata = store
            .borrow()
            .read_publication_metadata(self.profile)
            .unwrap();
        assert_eq!(metadata.frontier, frontier as u64);
        let mut session =
            resume_paired_indexed_publication_at(store.clone(), &self.signature, &metadata)
                .unwrap_or_else(|error| panic!("attach indexed frontier {frontier}: {error:?}"));
        if let (Some(start), Some(end)) = (start, measure(store, counts)) {
            report_reads("attach", frontier, start, end);
        }
        let machine = session.machine_mut();
        machine
            .validate_native_child_history(&self.catalog)
            .unwrap();
        assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
        assert_eq!(self.transaction(machine, frontier), metadata.transaction);
        ceilings(machine);
        println!("validated combined frontier={frontier}");
        session
    }

    fn transaction(&self, machine: &Interp, frontier: usize) -> Vec<u8> {
        if frontier == 0 {
            Vec::new()
        } else {
            phase_transaction(machine, self.child, frontier, self.branch)
        }
    }

    fn input(&self, index: usize) -> (&str, &AuthorizedCombinedScript<'_, '_>) {
        let settle = match self.branch {
            "fulfill" => 2,
            "reject" => 3,
            _ => unreachable!(),
        };
        match index {
            0..=5 => {
                let driver = [0, 1, settle, 4, 5, 6][index];
                (DRIVERS[driver], &self.drivers[driver])
            }
            6 | 8 => (MAP_DRIVERS[1], &self.map_drivers[1]),
            7 => (MAP_DRIVERS[2], &self.map_drivers[2]),
            _ => unreachable!(),
        }
    }

    fn deliver(
        &self,
        session: &mut StoreSession,
        index: usize,
        fuel: u64,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        let (name, script) = self.input(index);
        session
            .run_indexed_child_delivery(
                script,
                delivery_limits(fuel),
                DeliveryControl::default(),
                self.catalog.clone(),
            )
            .unwrap_or_else(|error| panic!("indexed store fault during {name}: {error:?}"))
    }

    fn execute<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        counts: Option<fn(&S) -> TrialReadCounts>,
        begin: usize,
        end: usize,
        exact: Option<u64>,
        memory: bool,
    ) {
        if begin == 0 {
            self.bootstrap(&mut *store.borrow_mut());
        }
        let mut session = self.attach(&store, counts, begin);
        if let Some(exact) = exact {
            let before = store.borrow().read_publication(self.profile).unwrap();
            let manifest = store.borrow().manifest().unwrap();
            let sections = store.borrow().small_section_hashes().unwrap();
            let refused = self.deliver(&mut session, 2, exact.checked_sub(1).unwrap());
            assert!(
                matches!(&refused, Err(DeliveryError::Fuel { attempted_whole: Some(whole), .. }) if *whole == exact),
                "{refused:?}"
            );
            drop(session);
            assert_eq!(
                store.borrow().read_publication(self.profile).unwrap(),
                before
            );
            assert_eq!(store.borrow().manifest().unwrap(), manifest);
            assert_eq!(store.borrow().small_section_hashes().unwrap(), sections);
            println!("combined short refusal {refused:?}");
            session = self.attach(&store, counts, begin);
        }
        for index in begin..end {
            let (name, script) = self.input(index);
            let exact = exact.filter(|_| index == 2);
            let start = measure(&store, counts);
            let outcome = self
                .deliver(&mut session, index, exact.unwrap_or(FUNDED))
                .unwrap_or_else(|error| panic!("indexed {name}: {error:?}"));
            if let Some(start) = start {
                if index >= 6 {
                    let end = measure(&store, counts).unwrap();
                    report_reads("map", index + 1, start, end);
                    assert_eq!(end.key_reads - start.key_reads, 1);
                    assert_eq!(end.rows - start.rows, 1);
                }
            }
            if exact.is_some() {
                assert_eq!(outcome.receipt.remaining, 0);
            }
            match index {
                6 | 8 => {
                    let [output] = outcome.outputs.as_slice() else {
                        panic!("expected one indexed Map output");
                    };
                    assert_eq!(output.bytes, [if index == 6 { 41 } else { 42 }]);
                }
                7 => assert!(outcome.outputs.is_empty()),
                _ => {}
            }
            let frontier = index + 1;
            let transaction = self.transaction(session.machine(), frontier);
            let deliveries = [(name, script.verified().artifact_id(), &outcome)];
            {
                let mut store = store.borrow_mut();
                let before = store.read_publication(self.profile).unwrap();
                let request =
                    publication_request(&before, self.profile, frontier, &deliveries, transaction);
                session.set_cranks(frontier as u64);
                checkpoint_publication_to_store(
                    &mut session,
                    &self.signature,
                    &mut *store,
                    &request,
                )
                .unwrap_or_else(|error| panic!("publish indexed {name}: {error:?}"));
                let after = store.read_publication(self.profile).unwrap();
                report_publication(&*store, &before, &after, &request, frontier, &deliveries);
            }
            if memory {
                drop(session);
                session = self.attach(&store, counts, frontier);
            }
        }
    }
}

fn measure<S>(
    store: &Rc<RefCell<S>>,
    counts: Option<fn(&S) -> TrialReadCounts>,
) -> Option<TrialReadCounts> {
    counts.map(|counts| counts(&*store.borrow()))
}

pub(super) fn report_reads(
    phase: &str,
    frontier: usize,
    start: TrialReadCounts,
    end: TrialReadCounts,
) {
    println!(
        "indexed {phase} frontier={frontier} header_rows={} key_reads={} rows={} slot_records={} slot_pages={} chunk_extents={} logical_bytes={}",
        end.header_rows - start.header_rows,
        end.key_reads - start.key_reads,
        end.rows - start.rows,
        end.slot_records - start.slot_records,
        end.slot_pages - start.slot_pages,
        end.chunk_extents - start.chunk_extents,
        end.logical_bytes - start.logical_bytes,
    );
}
