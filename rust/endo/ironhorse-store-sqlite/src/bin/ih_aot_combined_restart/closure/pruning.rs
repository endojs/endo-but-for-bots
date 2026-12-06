//! Restart a verified child across Map retirement, physical pruning, and exact collection.
use super::{
    authorize_roots, base_profile, bindings, delivery_limits, publication_request, read_atom,
    report_publication, report_reads, History, PointWitness, ScaleSeed, FUNDED, GC_BUDGET,
    GC_GEOMETRY, GC_LIMITS, OBJECT_SLOTS, POINT_ENCODING, TAG,
};
use crate::{digest, fresh_machine};
use ironhorse_snapshot::{
    format::Version,
    machine::{
        catch_store_fault, checkpoint_publication_to_store, resume_paired_indexed_publication_at,
    },
    publication::PublicationHead,
    store::{CommitToken, HeapStore, MemoryStore, STORE_SCHEMA_VERSION},
    Signature,
};
use ironhorse_store_sqlite::{trial_map::TrialReadAccess, SqliteHeapStore};
use ironhorse_vm::{
    aot::{
        AuthorizedCombinedScript, ChildCatalogArtifact, ColdVerificationBudget, NativeChildCatalog,
        SourceBinding, VerifiedCombinedScript, MAPPED_SCRIPT_CONTEXT,
    },
    sha256::{hex, Sha256},
    DeliveryCompletion, DeliveryControl, DeliveryLimits,
};
use std::{cell::RefCell, collections::BTreeSet, path::Path, rc::Rc};

pub(crate) const END: usize = 6;
const DRIVERS: [&str; 4] = [
    "closurePruneSeed",
    "closureClear",
    "closurePruneObserve",
    "closurePruneReobserve",
];
const DOMAIN: &str = "IH-AOT-NATIVE-COMBINED-M6A1-CLOSURE-PRUNING-1";
const COLLECT_INPUT: &[u8] = b"IH-AOT-CLOSURE-PRUNING-COLLECT-LARGE-1";
const NOTIFY_INPUT: &[u8] = b"IH-AOT-CLOSURE-PRUNING-NOTIFY-1";
const OBSERVE_RECORDS: usize = 9;

#[derive(Clone, Copy)]
pub(crate) struct Maintenance<'a> {
    pub trust: &'a str,
    pub prune: Option<(&'a str, u32, bool)>,
}

pub(super) struct Run<'a, 'v, 'w> {
    pub db: &'a Path,
    pub maintenance: (Maintenance<'a>, &'a MaintenanceAtoms),
    pub size: u32,
    pub begin: usize,
    pub end: usize,
    pub catalog: Rc<NativeChildCatalog>,
    pub child: &'a VerifiedCombinedScript<'w>,
    pub seed: &'a AuthorizedCombinedScript<'v, 'w>,
    pub fill: ScaleSeed<'a, 'v, 'w>,
}

pub(crate) struct MaintenanceAtoms {
    wires: Vec<Vec<u8>>,
    sources: Vec<Vec<u16>>,
}

impl MaintenanceAtoms {
    pub(crate) fn load(directory: &Path, trust: &str, remaining: &mut usize) -> Self {
        let wires: Vec<_> = std::iter::once("closurePruneWeak")
            .chain(DRIVERS)
            .map(|name| read_atom(&directory.join(format!("{name}.aot")), remaining))
            .collect();
        let sources = bindings(
            &directory.join("indexed-closure-pruning-bindings.bin"),
            trust,
            &wires,
        );
        Self { wires, sources }
    }

    pub(crate) fn mapped(&self) -> ChildCatalogArtifact<'_> {
        ChildCatalogArtifact {
            wire: &self.wires[0],
            binding: SourceBinding {
                artifact_id: digest(&self.wires[0]),
                context: MAPPED_SCRIPT_CONTEXT,
                entry: 0,
                source: &self.sources[0],
            },
        }
    }
}

pub(super) fn run(options: Run<'_, '_, '_>, mut budget: ColdVerificationBudget) {
    let Run {
        db,
        maintenance: (maintenance, atoms),
        size,
        begin,
        end,
        catalog,
        child,
        seed,
        fill,
    } = options;
    assert!(matches!(size, 1024 | 1_000_000));
    let verified: Vec<_> = atoms.wires[1..]
        .iter()
        .zip(DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let scripts = authorize_roots(&verified, &atoms.sources[1..]);
    let mut profile = base_profile(DOMAIN, &catalog);
    profile.update(COLLECT_INPUT);
    profile.update(NOTIFY_INPUT);
    profile.update(POINT_ENCODING);
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&size.to_be_bytes());
    profile.update(&OBJECT_SLOTS.to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    profile.update(&GC_BUDGET.to_be_bytes());
    profile.update(&GC_LIMITS.max_slots.to_be_bytes());
    profile.update(&GC_LIMITS.max_rows.to_be_bytes());
    profile.update(&(GC_LIMITS.max_chunk_bytes as u64).to_be_bytes());
    profile.update(&(OBSERVE_RECORDS as u64).to_be_bytes());
    profile.update(seed.verified().artifact_id());
    for script in &scripts {
        profile.update(script.verified().artifact_id());
    }
    fill.bind(&mut profile);
    let profile = profile.finalize();
    println!("closure profile size={size} digest={}", hex(&profile));
    let history = History {
        profile,
        signature: Signature::new(format!("IH-M6A-1/{}", hex(&profile))),
        catalog,
        child,
        seed,
        observe: &scripts[2],
        fill,
        size,
        objects: true,
        collection_first: false,
    };
    if db == Path::new(":memory:") {
        assert_eq!(begin, 0);
        assert!(maintenance.prune.is_none());
        let mut store = MemoryStore::new_allocator_collection_publication();
        bootstrap(&history, &scripts[0], &mut store, true);
        run_inputs(&history, &scripts, store, begin, end, None);
        return;
    }
    let create = begin == 0 && !db.exists();
    let mut store = if create {
        SqliteHeapStore::create_allocator_collection_publication(db, profile)
    } else {
        SqliteHeapStore::open_allocator_collection_publication(db, profile)
    }
    .expect("open closure pruning publication");
    if create {
        bootstrap(&history, &scripts[0], &mut store, true);
    }
    if let Some((expected_heap, limit, drain)) = maintenance.prune {
        assert_eq!((begin, end), (1, 1));
        let before = store.read_publication(profile).unwrap();
        let manifest = store.manifest().unwrap();
        assert_eq!(before.frontier, begin as u64);
        let expected = PublicationHead {
            heap: parse_heap(expected_heap),
            revision: begin as u64,
        };
        #[cfg(feature = "publication-test-hooks")]
        crate::install_commit_exit_hook();
        let removed = store
            .prune_retired_map_rows(profile, expected, limit)
            .expect("prune retired closure Map rows at exact head");
        println!("validated combined frontier={begin}");
        if drain {
            let mut total = removed;
            let mut calls = 1;
            let mut last = removed;
            while last != 0 {
                last = store
                    .prune_retired_map_rows(profile, expected, limit)
                    .expect("drain retired closure Map rows at exact head");
                calls += 1;
                total += last;
            }
            println!(
                "closure prune drain removed={total} limit={limit} calls={calls} terminal={last}"
            );
        } else {
            println!("closure prune removed={removed} limit={limit}");
        }
        assert_eq!(store.read_publication(profile).unwrap(), before);
        assert_eq!(store.manifest().unwrap(), manifest);
        store.close().expect("close pruned closure publication");
        return;
    }
    run_inputs(&history, &scripts, store, begin, end, Some(|store| store))
        .close()
        .expect("close closure pruning publication");
}

pub(super) fn bootstrap(
    history: &History<'_, '_, '_>,
    weak_seed: &AuthorizedCombinedScript<'_, '_>,
    store: &mut dyn HeapStore,
    full_size: bool,
) {
    let mut machine = fresh_machine(&history.catalog);
    history.ceilings(&mut machine);
    let quiet = DeliveryLimits {
        fuel: FUNDED,
        max_output_records: 0,
        max_output_bytes: 0,
    };
    let outcome = history
        .seed
        .run_child_delivery(&mut machine, quiet, history.catalog.clone())
        .expect("seed shared-child closure");
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    if full_size {
        history.fill.run(&mut machine, history.catalog.clone());
    }
    let outcome = weak_seed
        .run_child_delivery(&mut machine, quiet, history.catalog.clone())
        .expect("seed weak references and finalizer");
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    history.bootstrap_filled(store, machine, if full_size { history.size } else { 2 });
}

type SqliteDiagnostics<S> = Option<fn(&S) -> &SqliteHeapStore>;

fn run_inputs<S: HeapStore + 'static>(
    history: &History<'_, '_, '_>,
    scripts: &[AuthorizedCombinedScript<'_, '_>],
    store: S,
    begin: usize,
    end: usize,
    diagnostics: SqliteDiagnostics<S>,
) -> S {
    assert_eq!(
        store
            .read_publication_metadata(history.profile)
            .unwrap()
            .frontier,
        begin as u64
    );
    println!("validated combined frontier={begin}");
    let store = Rc::new(RefCell::new(store));
    for frontier in begin + 1..=end {
        execute(history, &store, scripts, frontier, diagnostics);
    }
    Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("closure pruning VM still attached"))
        .into_inner()
}

fn parse_heap(hex: &str) -> CommitToken {
    assert_eq!(hex.len(), 32);
    let mut bytes = [0; 16];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("expected hex heap token");
    }
    CommitToken(bytes)
}

fn execute<S: HeapStore + 'static>(
    history: &History<'_, '_, '_>,
    store: &Rc<RefCell<S>>,
    scripts: &[AuthorizedCombinedScript<'_, '_>],
    frontier: usize,
    diagnostics: SqliteDiagnostics<S>,
) {
    let measure = || diagnostics.map(|sqlite| sqlite(&store.borrow()).trial_read_counts());
    let cold = matches!(frontier, 3 | 5);
    let cold_start = measure();
    let cold_diagnostics = diagnostics.filter(|_| cold);
    if let Some(sqlite) = cold_diagnostics {
        sqlite(&store.borrow()).start_trial_read_trace();
    }
    let profile = history.profile;
    let before = store.borrow().read_publication(profile).unwrap();
    let base = store.borrow().manifest().unwrap();
    let (headers, inventory) = store.borrow().mutable_map_directory().unwrap();
    let [header] = headers.as_slice() else {
        panic!("expected one indexed Map");
    };
    assert_eq!(header.count, if frontier == 1 { history.size } else { 1 });
    let witness = PointWitness::from_transaction(&before.transaction);
    assert_eq!(header.owner, witness.map);
    let mut session =
        resume_paired_indexed_publication_at(store.clone(), &history.signature, &before.metadata)
            .expect("attach indexed closure for pruning history");
    let machine = session.machine_mut();
    machine
        .validate_native_child_history(&history.catalog)
        .unwrap();
    assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
    history.ceilings(machine);
    assert_eq!(
        transaction(witness, history, machine, frontier - 1),
        before.transaction
    );
    let attach_trace = cold_diagnostics.map(|sqlite| take_cold_trace(sqlite(&store.borrow())));
    let start = measure();
    let catalog = &history.catalog;
    let control = DeliveryControl::default();
    let gc_fuel = GC_BUDGET;
    #[cfg(feature = "publication-test-hooks")]
    let gc_fuel =
        std::env::var("IH_CLOSURE_COLLECTION_FUEL").map_or(gc_fuel, |v| v.parse().unwrap());
    let (name, input, outcome) = match frontier {
        1 => (
            DRIVERS[1],
            *scripts[1].verified().artifact_id(),
            session.run_indexed_child_delivery(
                &scripts[1],
                delivery_limits(FUNDED),
                control,
                catalog.clone(),
            ),
        ),
        2 => (
            "closurePruneCollect",
            digest(COLLECT_INPUT),
            session.run_indexed_child_collection_with_geometry(
                &*store.borrow(),
                before.head,
                delivery_limits(gc_fuel),
                GC_GEOMETRY,
                catalog,
            ),
        ),
        3 | 5 => {
            let driver = if frontier == 3 { 2 } else { 3 };
            let script = &scripts[driver];
            (
                DRIVERS[driver],
                *script.verified().artifact_id(),
                session.run_indexed_child_delivery(
                    script,
                    DeliveryLimits {
                        max_output_records: OBSERVE_RECORDS,
                        ..delivery_limits(FUNDED)
                    },
                    control,
                    catalog.clone(),
                ),
            )
        }
        4 | 6 => (
            "closurePruneNotify",
            digest(NOTIFY_INPUT),
            session.run_indexed_child_notification(
                delivery_limits(FUNDED),
                control,
                catalog.clone(),
            ),
        ),
        _ => unreachable!(),
    };
    let outcome = outcome.expect("store fault in closure pruning history");
    #[cfg(feature = "publication-test-hooks")]
    if frontier == 2 {
        if let Err(ironhorse_vm::DeliveryError::Fuel {
            attempted_raw: Some(raw),
            attempted_whole: Some(whole),
            last_settled_raw: settled,
        }) = outcome
        {
            assert!(settled < raw && gc_fuel < whole);
            assert_eq!(store.borrow().manifest().unwrap(), base);
            assert_eq!(store.borrow().read_publication(profile).unwrap(), before);
            drop(session);
            println!("closure collection fuel refusal budget={gc_fuel} attempted_raw={raw} attempted_whole={whole} settled={settled}");
            std::process::exit(83);
        }
    }
    let outcome = outcome.unwrap_or_else(|error| panic!("closure pruning input {name}: {error:?}"));
    let guest_trace = cold_diagnostics.map(|sqlite| take_cold_trace(sqlite(&store.borrow())));
    if let (Some(start), Some(reads)) = (start, measure()) {
        let stage = match frontier {
            2 => "collect",
            3 | 5 => "map",
            _ => name,
        };
        report_reads(stage, frontier, start, reads);
        if cold {
            assert_eq!(reads.key_reads - start.key_reads, 1);
        }
        assert_eq!(
            reads.rows - start.rows,
            if matches!(frontier, 4 | 6) { 0 } else { 1 }
        );
    }
    let outputs: Vec<_> = outcome
        .outputs
        .iter()
        .map(|record| record.bytes.as_slice())
        .collect();
    let expected: &[&[u8]] = match frontier {
        1 | 2 | 6 => &[],
        3 => &[
            &[2, 2, 0, 7, 1, 1, 1, 0],
            &[17, 19, 23],
            &[17, 19, 31],
            &[19, 31],
            &[11],
            &[13],
            &[14],
            &[15],
            &[21],
        ],
        4 => &[&[11, 7], &[111, 7]],
        5 => &[
            &[4, 4, 0, 7, 1, 1, 1, 11],
            &[17, 19, 31],
            &[17, 19, 31],
            &[19, 31],
        ],
        _ => unreachable!(),
    };
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outputs, expected);
    if frontier == 2 {
        assert_eq!(outcome.dispatched, 0);
        assert_eq!(store.borrow().manifest().unwrap(), base);
    }
    let transaction = transaction(witness, history, session.machine(), frontier);
    let deliveries = [(name, &input, &outcome)];
    let request = publication_request(&before, profile, frontier, &deliveries, transaction);
    session.set_cranks(frontier as u64);
    let mut store = store.borrow_mut();
    #[cfg(feature = "publication-test-hooks")]
    crate::install_commit_exit_hook();
    catch_store_fault(|| {
        checkpoint_publication_to_store(&mut session, &history.signature, &mut *store, &request)
    })
    .unwrap_or_else(|error| panic!("publish closure pruning input {name}: {error:?}"));
    let after = store.read_publication(profile).unwrap();
    report_publication(&*store, &before, &after, &request, frontier, &deliveries);
    drop(session);
    if let (Some(sqlite), Some(cold_start), Some(attach), Some(guest)) =
        (cold_diagnostics, cold_start, attach_trace, guest_trace)
    {
        let sqlite = sqlite(&store);
        let publish = AllocatorTrace::from_reads(&sqlite.take_trial_read_trace());
        attach.report(frontier, "attach");
        guest.report(frontier, "guest");
        publish.report(frontier, "publish");
        let total = attach.followed_by(guest).followed_by(publish);
        total.report(frontier, "cold");
        let cold_end = sqlite.trial_read_counts();
        report_reads("cold", frontier, cold_start, cold_end);
        println!(
            "indexed cold-allocator frontier={frontier} segments={} segment_bytes={} probes={} memberships={}",
            cold_end.free_segments_read - cold_start.free_segments_read,
            cold_end.free_segment_bytes_read - cold_start.free_segment_bytes_read,
            cold_end.free_membership_probes - cold_start.free_membership_probes,
            cold_end.free_segment_memberships_read - cold_start.free_segment_memberships_read,
        );
        assert_eq!(cold_end.rows - cold_start.rows, 1);
        assert_eq!(
            total.probes,
            cold_end.free_membership_probes - cold_start.free_membership_probes
        );
        assert_eq!(
            total.segments.len() as u64,
            cold_end.free_segments_read - cold_start.free_segments_read,
        );
    }
    let (headers, next_inventory) = store.mutable_map_directory().unwrap();
    let [next] = headers.as_slice() else {
        panic!("expected one indexed Map after publication");
    };
    assert_eq!(next.count, 1);
    assert_eq!(next.owner, header.owner);
    assert_eq!(next.scope.namespace, header.scope.namespace);
    if frontier == 1 {
        assert_eq!(next.scope.generation, header.scope.generation + 1);
        assert_eq!(next_inventory.rows, inventory.rows + 1);
    } else {
        assert_eq!(next, header);
        assert_eq!(next_inventory, inventory);
    }
    let committed = store.manifest().unwrap();
    assert_eq!(
        committed.collections,
        base.collections + u64::from(frontier == 2)
    );
    if frontier == 2 {
        assert_eq!(committed.slot_count, base.slot_count);
        assert!(committed.free_len - base.free_len >= 2 * (history.size - 1));
    }
}

#[derive(Default)]
struct AllocatorTrace {
    probes: u64,
    slots: BTreeSet<u32>,
    segments: Vec<u32>,
}

impl AllocatorTrace {
    fn from_reads(events: &[TrialReadAccess]) -> Self {
        let mut result = Self::default();
        for event in events {
            match *event {
                TrialReadAccess::FreeMembership { slot } => {
                    result.probes += 1;
                    result.slots.insert(slot);
                }
                TrialReadAccess::FreeSegment { segment, .. } => result.segments.push(segment),
                _ => {}
            }
        }
        result
    }

    fn followed_by(mut self, next: Self) -> Self {
        self.probes += next.probes;
        self.slots.extend(next.slots);
        self.segments.extend(next.segments);
        self
    }

    fn report(&self, frontier: usize, phase: &str) {
        let mut hash = Sha256::new();
        for slot in &self.slots {
            hash.update(&slot.to_be_bytes());
        }
        let order = if self.segments.is_empty() {
            "-".to_string()
        } else {
            self.segments
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        println!(
            "indexed allocator-trace frontier={frontier} phase={phase} probes={} distinct={} segment_reads={} segment_order={order} slot_digest={}",
            self.probes,
            self.slots.len(),
            self.segments.len(),
            hex(&hash.finalize()),
        );
    }
}

fn take_cold_trace(store: &SqliteHeapStore) -> AllocatorTrace {
    let events = store.take_trial_read_trace();
    store.start_trial_read_trace();
    AllocatorTrace::from_reads(&events)
}

fn transaction(
    witness: PointWitness,
    history: &History<'_, '_, '_>,
    machine: &ironhorse_vm::Interp,
    frontier: usize,
) -> Vec<u8> {
    witness.transaction_at(machine, history.child, if frontier <= 2 { 1 } else { 4 })
}
