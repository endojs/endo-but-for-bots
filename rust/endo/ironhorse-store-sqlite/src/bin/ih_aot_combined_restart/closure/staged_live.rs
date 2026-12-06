//! Grouped delivery, retry and collection with all indexed Map values live.
use super::{
    authorize_roots, base_profile, bindings, delivery_limits, edge, pruning, read_atom,
    report_publication, report_reads, Accesses, History, PointWitness, ReadBitmaps, ScaleSeed,
    GC_BUDGET, GC_GEOMETRY, GC_LIMITS, OBJECT_SLOTS, POINT_ENCODING,
};
use crate::{digest, publication_request_with_ordinals, Delivery, FUNDED, TAG, USAGE};
use ironhorse_snapshot::{
    format::Version,
    machine::{
        checkpoint_publication_to_store, resume_paired_indexed_publication_at, StoreSession,
    },
    store::{HeapStore, MemoryStore, STORE_SCHEMA_VERSION},
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    aot::{
        AuthorizedCombinedScript, ColdVerificationBudget, NativeChildCatalog,
        VerifiedCombinedScript,
    },
    sha256::hex,
    value::Kind,
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryOutcome, Interp, Payload,
    SlotIndex,
};
use std::{
    cell::RefCell,
    ffi::OsString,
    io::{self, Write},
    path::Path,
    rc::Rc,
};

#[path = "staged_live/history.rs"]
mod history;

pub(crate) use history::publication_id as physical_publication_id;
use history::{Physical, PhysicalAction};

pub(super) const END: usize = 6;
const DOMAIN: &str = "IH-AOT-NATIVE-COMBINED-M6A1-CLOSURE-LIVE-1";
const DRIVERS: [&str; 3] = ["closureLiveSeed", "closureLiveA", "closureLiveProbe"];
const PROBE_RECORDS: usize = 7;
const COLLECT: &[u8] = b"IH-AOT-CLOSURE-LIVE-COLLECT-LARGE-1";
const NOTIFY: &[u8] = b"IH-AOT-CLOSURE-LIVE-NOTIFY-1";

#[derive(Clone, Copy)]
pub(crate) struct StagedLive<'a> {
    pub trust: &'a str,
    pub warm: bool,
    pub short: Option<u64>,
    pub exact: Option<u64>,
    physical: Option<Physical<'a>>,
}

impl<'a> StagedLive<'a> {
    pub(crate) fn parse(trust: &'a str, tail: &'a [OsString]) -> Self {
        let (physical, tail) = match tail {
            [mode, binding, options @ ..] if mode == "physical" => {
                let (action, remaining) = match options {
                    [command] if command == "prepare" => (PhysicalAction::Prepare, &[][..]),
                    [command] if command == "prune" => (PhysicalAction::Prune, &[][..]),
                    _ => (PhysicalAction::Run, options),
                };
                (
                    Some(Physical {
                        trust: binding.to_str().unwrap(),
                        action,
                    }),
                    remaining,
                )
            }
            _ => (None, tail),
        };
        let (warm, short, exact) = match tail {
            [] => (false, None, None),
            [warm] if warm == "warm" && physical.is_none() => (true, None, None),
            [short, exact] => (
                false,
                Some(short.to_str().unwrap().parse().unwrap()),
                Some(exact.to_str().unwrap().parse().unwrap()),
            ),
            _ => panic!("{USAGE}"),
        };
        Self {
            trust,
            warm,
            short,
            exact,
            physical,
        }
    }

    pub(crate) fn admits_physical_size(self, size: u32) -> bool {
        self.physical.is_some() && history::admits_size(size)
    }
}

pub(super) struct Run<'a, 'v, 'w> {
    pub db: &'a Path,
    pub directory: &'a Path,
    pub options: StagedLive<'a>,
    pub size: u32,
    pub begin: usize,
    pub end: usize,
    pub catalog: Rc<NativeChildCatalog>,
    pub child: &'a VerifiedCombinedScript<'w>,
    pub seed: &'a AuthorizedCombinedScript<'v, 'w>,
    pub fill: ScaleSeed<'a, 'v, 'w>,
    pub settle: &'a AuthorizedCombinedScript<'v, 'w>,
}

pub(super) fn run(
    options: Run<'_, '_, '_>,
    remaining: &mut usize,
    mut budget: ColdVerificationBudget,
) {
    let Run {
        db,
        directory,
        options,
        size,
        begin,
        end,
        catalog,
        child,
        seed,
        fill,
        settle,
    } = options;
    assert!(matches!(size, 1024 | 1_000_000) || options.admits_physical_size(size));
    if let Some(physical) = options.physical {
        assert_ne!(
            db,
            Path::new(":memory:"),
            "physical history requires SQLite"
        );
        if physical.action != PhysicalAction::Run {
            assert_eq!((begin, end), (0, 0));
        }
    }
    assert_ne!(begin, 1, "A is private");
    assert_ne!(end, 1, "publish A and B together");
    assert!(options.short.is_none() || (begin == 0 && end >= 2));
    assert!(!options.warm || (db == Path::new(":memory:") && begin == 0 && end >= 2));
    let wires = DRIVERS.map(|name| read_atom(&directory.join(format!("{name}.aot")), remaining));
    let sources = bindings(
        &directory.join("indexed-closure-live-bindings.bin"),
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
    let scripts = authorize_roots(&verified, &sources);
    let history_atoms = options
        .physical
        .map(|mode| history::Atoms::load(directory, mode.trust, remaining));
    let history_verified = history_atoms
        .as_ref()
        .map(|atoms| atoms.verify(&mut budget));
    let history_scripts = history_atoms
        .as_ref()
        .zip(history_verified.as_ref())
        .map(|(atoms, verified)| atoms.authorize(verified));

    let mut profile = base_profile(DOMAIN, &catalog);
    for label in [COLLECT, NOTIFY, POINT_ENCODING] {
        profile.update(label);
    }
    profile.update(&Version::current().encode());
    profile.update(&STORE_SCHEMA_VERSION.to_be_bytes());
    profile.update(&size.to_be_bytes());
    profile.update(&OBJECT_SLOTS.to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    profile.update(&(PROBE_RECORDS as u64).to_be_bytes());
    profile.update(&GC_BUDGET.to_be_bytes());
    profile.update(&GC_LIMITS.max_slots.to_be_bytes());
    profile.update(&GC_LIMITS.max_rows.to_be_bytes());
    profile.update(&(GC_LIMITS.max_chunk_bytes as u64).to_be_bytes());
    for script in [seed, settle].into_iter().chain(&scripts) {
        profile.update(script.verified().artifact_id());
    }
    fill.bind(&mut profile);
    let base_frontier = if let Some(scripts) = &history_scripts {
        history::bind(&mut profile, size, scripts);
        usize::try_from(history::base_frontier(size)).unwrap()
    } else {
        0
    };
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
    let live = Live {
        history: &history,
        a: &scripts[1],
        settle,
        options,
        base_frontier,
    };
    if db == Path::new(":memory:") {
        assert_eq!(begin, 0);
        let mut store = MemoryStore::new_allocator_collection_publication();
        pruning::bootstrap(&history, &scripts[0], &mut store, true);
        live.execute(Rc::new(RefCell::new(store)), None, begin, end);
        return;
    }
    let physical_action = options.physical.map(|mode| mode.action);
    let create = if let Some(action) = physical_action {
        let create = action == PhysicalAction::Prepare;
        assert_eq!(
            create,
            !db.exists(),
            "physical preparation requires a new database"
        );
        create
    } else {
        begin == 0 && !db.exists()
    };
    let mut store = if create {
        SqliteHeapStore::create_allocator_collection_publication(db, profile)
    } else {
        SqliteHeapStore::open_allocator_collection_publication(db, profile)
    }
    .expect("open live closure publication");
    if create {
        pruning::bootstrap(
            &history,
            &scripts[0],
            &mut store,
            options.physical.is_none(),
        );
    }
    let store = Rc::new(RefCell::new(store));
    match physical_action {
        Some(PhysicalAction::Prepare) => {
            history::prepare(&live, store.clone(), history_scripts.as_ref().unwrap());
        }
        Some(PhysicalAction::Prune) => history::prune(&mut store.borrow_mut(), profile, size),
        _ => live.execute(store.clone(), Some((|store| store, db)), begin, end),
    }
    Rc::try_unwrap(store)
        .unwrap_or_else(|_| panic!("live closure session still attached"))
        .into_inner()
        .close()
        .expect("close live closure publication");
}

struct Live<'a, 'v, 'w> {
    history: &'a History<'a, 'v, 'w>,
    a: &'a AuthorizedCombinedScript<'v, 'w>,
    settle: &'a AuthorizedCombinedScript<'v, 'w>,
    options: StagedLive<'a>,
    base_frontier: usize,
}

impl Live<'_, '_, '_> {
    fn attach<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        frontier: usize,
    ) -> (StoreSession, PointWitness) {
        self.attach_at(store, frontier, self.base_frontier)
    }

    fn attach_at<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        frontier: usize,
        base: usize,
    ) -> (StoreSession, PointWitness) {
        let absolute = base + frontier;
        let before = store
            .borrow()
            .read_publication_metadata(self.history.profile)
            .unwrap();
        assert_eq!(before.frontier, absolute as u64);
        let witness = PointWitness::from_transaction(&before.transaction);
        let mut session =
            resume_paired_indexed_publication_at(store.clone(), &self.history.signature, &before)
                .expect("attach live closure publication");
        assert_eq!(session.cranks(), absolute as u64);
        let machine = session.machine_mut();
        self.history.ceilings(machine);
        machine
            .validate_native_child_history(&self.history.catalog)
            .unwrap();
        assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
        let phase = match frontier {
            0 => 1,
            2..=5 => 3,
            6 => 4,
            _ => unreachable!(),
        };
        assert_eq!(
            witness.transaction_at(machine, self.history.child, phase),
            before.transaction
        );
        self.check_cell(machine, if frontier == 0 { 1 } else { 3 }, frontier >= 2);
        self.check_view_extensible(machine, frontier == 0);
        if frontier == 2 {
            let committed = before.last_proof.expect("group proof on reopen");
            let marker = if base > 0 {
                history::publication_id(absolute as u64)
            } else {
                [2; 16]
            };
            assert_eq!(committed.id, marker);
            let revision = if base > 0 {
                history::base_revision(self.history.size)
            } else {
                0
            };
            assert_eq!(committed.expected.revision, revision);
            assert_eq!(committed.committed, before.head);
            let publication = store
                .borrow()
                .read_publication(self.history.profile)
                .unwrap();
            let [batch] = &publication.pending[..] else {
                panic!("expected one grouped outbox batch")
            };
            assert_eq!(batch.proof, committed);
            let expected: &[&[u8]] = &[
                &[2, 2, 0, 7, 1],
                &[17, 19, 31],
                &[19, 31],
                &[1],
                &[11],
                &[13],
                &[2],
                &[14],
            ];
            assert!(batch.effects.iter().all(|effect| effect.tag == TAG));
            assert_eq!(
                batch
                    .effects
                    .iter()
                    .map(|effect| effect.bytes.as_slice())
                    .collect::<Vec<_>>(),
                expected
            );
            println!("closure live recovered frontier={absolute} inputs=2");
        }
        println!("validated combined frontier={absolute}");
        (session, witness)
    }

    fn capture_cell(&self, machine: &Interp) -> (SlotIndex, SlotIndex) {
        let root = machine.native_child_snapshot_root().unwrap();
        let first = edge(machine, root, "first");
        let home = machine.native_child_snapshot_environment(first, 1).unwrap();
        let shared = edge(machine, edge(machine, root, "saved"), "shared");
        let (_, cells) = machine
            .check_combined_callable(
                self.history.child,
                first,
                1,
                edge(machine, shared, "read"),
                shared,
            )
            .unwrap();
        let [cell] = cells[..] else {
            panic!("expected one retained shared cell")
        };
        (cell, home)
    }

    fn check_cell(&self, machine: &Interp, expected: i32, wrote_witness: bool) {
        let (cell, home) = self.capture_cell(machine);
        self.check_cell_slots(machine, cell, home, expected, wrote_witness);
    }

    fn check_view_extensible(&self, machine: &Interp, expected: bool) {
        // XS_DONT_PATCH_FLAG on the instance record is the bit read by
        // ordinary Object.isExtensible. Inspect it without guest execution.
        const DONT_PATCH: u8 = 16;
        let root = machine.native_child_snapshot_root().unwrap();
        let live = edge(machine, edge(machine, root, "weakState"), "live");
        let record = machine.slots().get(live);
        assert_eq!(record.kind, Kind::Instance);
        assert_eq!(
            record.flag & DONT_PATCH == 0,
            expected,
            "live view extensibility"
        );
    }

    fn check_cell_slots(
        &self,
        machine: &Interp,
        cell: SlotIndex,
        home: SlotIndex,
        expected: i32,
        wrote_witness: bool,
    ) {
        assert_eq!(machine.slots().get(cell).value, Payload::Integer(expected));
        let witness = machine.snapshot_own_data_property(home, "witness");
        if wrote_witness {
            assert_eq!(witness.unwrap().value, Payload::Integer(expected));
        } else {
            assert!(witness.is_none());
        }
    }

    fn deliver(
        &self,
        session: &mut StoreSession,
        script: &AuthorizedCombinedScript<'_, '_>,
        fuel: u64,
        control: DeliveryControl,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        session
            .run_indexed_child_delivery(
                script,
                delivery_limits(fuel),
                control,
                self.history.catalog.clone(),
            )
            .expect("store fault in live closure delivery")
    }

    fn publish<S: HeapStore>(
        &self,
        store: &RefCell<S>,
        session: &mut StoreSession,
        witness: PointWitness,
        first: usize,
        phase: usize,
        deliveries: &[Delivery<'_>],
    ) {
        let transaction = witness.transaction_at(session.machine(), self.history.child, phase);
        let mut store = store.borrow_mut();
        let before = store.read_publication(self.history.profile).unwrap();
        let first = self.base_frontier + first;
        let request = publication_request_with_ordinals(
            &before,
            self.history.profile,
            first,
            deliveries,
            transaction,
            self.base_frontier > 0,
        );
        session.set_cranks(before.frontier + request.input_count);
        #[cfg(feature = "publication-test-hooks")]
        crate::install_commit_exit_hook();
        checkpoint_publication_to_store(session, &self.history.signature, &mut *store, &request)
            .unwrap_or_else(|error| panic!("publish live closure input {first}: {error:?}"));
        let after = store.read_publication(self.history.profile).unwrap();
        report_publication(&*store, &before, &after, &request, first, deliveries);
    }

    fn group<S: HeapStore + 'static>(&self, store: Rc<RefCell<S>>) -> (StoreSession, PointWitness) {
        let before = store
            .borrow()
            .read_publication(self.history.profile)
            .unwrap();
        let manifest = store.borrow().manifest().unwrap();
        let sections = store.borrow().small_section_hashes().unwrap();
        let check_private = || {
            let store = store.borrow();
            assert_eq!(
                store.read_publication(self.history.profile).unwrap(),
                before
            );
            assert_eq!(store.manifest().unwrap(), manifest);
            assert_eq!(store.small_section_hashes().unwrap(), sections);
        };
        let (mut session, witness) = self.attach(store.clone(), 0);
        let control = DeliveryControl::default;
        let a = self
            .deliver(&mut session, self.a, FUNDED, control())
            .expect("stage live A");
        check_outputs(&a, &[&[2, 2, 0, 7, 1], &[17, 19, 31], &[19, 31]]);
        let (cell, home) = self.capture_cell(session.machine());
        self.check_cell_slots(session.machine(), cell, home, 2, false);
        self.check_view_extensible(session.machine(), false);
        let staged = witness.transaction_at(session.machine(), self.history.child, 2);
        check_private();

        if let Some(short) = self.options.short {
            let dispatch_start = session.machine().dispatch_count();
            let result = self.deliver(&mut session, self.settle, short, control());
            let failed_dispatch = session.machine().dispatch_count() - dispatch_start;
            assert!(
                matches!(&result, Err(DeliveryError::Fuel {
                attempted_raw: Some(raw), attempted_whole: Some(whole), last_settled_raw: settled,
            }) if *whole > short && settled < raw),
                "{result:?}"
            );
            self.check_cell_slots(session.machine(), cell, home, 3, true);
            check_private();
            // The indexed API invalidates this VM on fuel refusal. The staged A
            // receipt and transaction stay private and are reproduced on a fresh attachment.
            drop(session);
            println!("combined staged failure dispatch={failed_dispatch}");
            println!("combined staged refusal {result:?}");
            if std::env::var_os("IH_COMBINED_STAGED_PAUSE").is_some_and(|value| value == "1") {
                io::stdout().flush().unwrap();
                let mut line = String::new();
                io::stdin().read_line(&mut line).unwrap();
                assert_eq!(line, "\n", "expected staged retry signal");
            }
            (session, _) = self.attach(store.clone(), 0);
            let replay = self
                .deliver(
                    &mut session,
                    self.a,
                    FUNDED,
                    DeliveryControl {
                        max_dispatches: Some(a.dispatched),
                        ..control()
                    },
                )
                .expect("reconstruct live A under its original dispatch ceiling");
            assert_eq!(replay, a);
            assert_eq!(
                witness.transaction_at(session.machine(), self.history.child, 2),
                staged
            );
            self.check_cell(session.machine(), 2, false);
            self.check_view_extensible(session.machine(), false);
            check_private();
            println!(
                "combined replayed prefix frontier={}",
                self.base_frontier + 1
            );
        }
        let b = self
            .deliver(
                &mut session,
                self.settle,
                self.options.exact.unwrap_or(FUNDED),
                control(),
            )
            .expect("funded live B");
        if self.options.exact.is_some() {
            assert_eq!(b.receipt.remaining, 0);
        }
        check_outputs(&b, &[&[1], &[11], &[13], &[2], &[14]]);
        self.check_cell(session.machine(), 3, true);
        check_private();
        let deliveries = [
            (DRIVERS[1], self.a.verified().artifact_id(), &a),
            ("fulfill", self.settle.verified().artifact_id(), &b),
        ];
        self.publish(&store, &mut session, witness, 1, 3, &deliveries);
        (session, witness)
    }

    fn execute<S: HeapStore + 'static>(
        &self,
        store: Rc<RefCell<S>>,
        sqlite: Option<(fn(&S) -> &SqliteHeapStore, &Path)>,
        begin: usize,
        end: usize,
    ) {
        if begin == end {
            self.attach(store, begin);
            return;
        }
        let mut warm = if begin == 0 {
            let grouped = self.group(store.clone());
            self.options.warm.then_some(grouped)
        } else {
            None
        };
        for frontier in (begin + 1).max(3)..=end {
            let absolute = self.base_frontier + frontier;
            let cold = frontier == 6;
            let measure = || sqlite.map(|(sqlite, _)| sqlite(&store.borrow()).trial_read_counts());
            if cold {
                if let Some((sqlite, _)) = sqlite {
                    sqlite(&store.borrow()).start_trial_read_trace();
                }
            }
            let start = measure();
            let (mut session, witness) = warm
                .take()
                .unwrap_or_else(|| self.attach(store.clone(), frontier - 1));
            assert_eq!(session.cranks(), (absolute - 1) as u64);
            let committed = store.borrow().manifest().unwrap();
            let (name, input, outcome) = match frontier {
                3 => {
                    let head = store
                        .borrow()
                        .read_publication_metadata(self.history.profile)
                        .unwrap()
                        .head;
                    (
                        "closureLiveCollect",
                        digest(COLLECT),
                        session
                            .run_indexed_child_collection_with_geometry(
                                &*store.borrow(),
                                head,
                                delivery_limits(GC_BUDGET),
                                GC_GEOMETRY,
                                &self.history.catalog,
                            )
                            .expect("store fault collecting live Map"),
                    )
                }
                4 | 5 => (
                    "closureLiveNotify",
                    digest(NOTIFY),
                    session
                        .run_indexed_child_notification(
                            delivery_limits(FUNDED),
                            DeliveryControl::default(),
                            self.history.catalog.clone(),
                        )
                        .expect("store fault notifying live closure"),
                ),
                6 => {
                    let point_start = measure();
                    let outcome = session
                        .run_indexed_child_delivery(
                            self.history.observe,
                            ironhorse_vm::DeliveryLimits {
                                max_output_records: PROBE_RECORDS,
                                ..delivery_limits(FUNDED)
                            },
                            DeliveryControl::default(),
                            self.history.catalog.clone(),
                        )
                        .expect("store fault in cold live closure probe");
                    if let (Some(start), Some(end)) = (point_start, measure()) {
                        report_reads("map", absolute, start, end);
                        assert_eq!(end.key_reads - start.key_reads, 1);
                        assert_eq!(end.rows - start.rows, 1);
                    }
                    (
                        DRIVERS[2],
                        *self.history.observe.verified().artifact_id(),
                        outcome,
                    )
                }
                _ => unreachable!(),
            };
            let outcome = outcome.unwrap_or_else(|error| panic!("live closure {name}: {error:?}"));
            let expected: &[&[u8]] = match frontier {
                3 | 5 => &[],
                4 => &[&[11, 7], &[111, 7]],
                6 => &[
                    &[3, 0, 7, 1, 1, 1, 11],
                    &[17, 19, 31],
                    &[19, 31],
                    &[3],
                    &[15],
                    &[4],
                    &[21],
                ],
                _ => unreachable!(),
            };
            check_outputs(&outcome, expected);
            if frontier == 3 {
                assert_eq!(outcome.dispatched, 0);
                if let (Some(start), Some(end)) = (start, measure()) {
                    report_reads("collect", absolute, start, end);
                    assert_eq!(end.rows - start.rows, self.history.size as u64);
                }
            }
            let phase = if cold { 4 } else { 3 };
            self.publish(
                &store,
                &mut session,
                witness,
                frontier,
                phase,
                &[(name, &input, &outcome)],
            );
            let after = store.borrow().manifest().unwrap();
            assert_eq!(after.cranks, absolute as u64);
            assert_eq!(
                after.collections,
                committed.collections + u64::from(frontier == 3)
            );
            if frontier == 3 {
                assert_eq!(after.slot_count, committed.slot_count);
                println!(
                    "closure live collected size={} collections={}",
                    self.history.size, after.collections
                );
            }
            warm = self.options.warm.then_some((session, witness));
            if self.options.warm {
                println!("closure live warm frontier={frontier}");
            }
            if cold {
                if let (Some(start), Some(end)) = (start, measure()) {
                    report_reads("cold", absolute, start, end);
                }
                if let Some((sqlite, db)) = sqlite {
                    let store = store.borrow();
                    let events = sqlite(&store).take_trial_read_trace();
                    let mut bitmaps = ReadBitmaps::new();
                    bitmaps.record(&events);
                    bitmaps.write(db, absolute - 1, absolute);
                    let first_ordinal = if self.base_frontier > 0 { 2 } else { 0 };
                    let totals: Accesses = witness.accesses_at(&events, first_ordinal);
                    assert_eq!(totals.selected_rows, 1);
                    assert_eq!(totals.cold_owner_records + totals.cold_property_records, 0);
                    witness.report_trace(absolute, totals);
                }
            }
        }
    }
}

fn check_outputs(outcome: &DeliveryOutcome, expected: &[&[u8]]) {
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    let outputs: Vec<_> = outcome
        .outputs
        .iter()
        .map(|record| record.bytes.as_slice())
        .collect();
    assert_eq!(outputs, expected);
}
