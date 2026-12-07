//! Consumer for the frozen pending-finally publication history.
#![forbid(unsafe_code)]
use ironhorse_snapshot::{
    machine::{
        begin_publication_store_session, checkpoint_publication_to_store, resume_publication_at,
        StoreSession,
    },
    publication::{
        Effect, PublicationProfile, PublicationRequest, PublicationSnapshot, Reconciliation,
    },
    store::{HeapStore, MemoryStore},
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    aot::{
        AuthorizedCombinedScript, AwaitBinding, AwaitCompletion, ChildCatalogArtifact, ChildGrant,
        ColdVerificationBudget, NativeChildCatalog, SourceBinding, VerifiedCombinedScript,
        MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES, TRUSTED_SCRIPT_CONTEXT,
    },
    sha256::{hex, Sha256},
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome, Interp,
    Kind, Payload, Slot, SlotIndex,
};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    path::Path,
    rc::Rc,
};

#[path = "ih_aot_combined_restart/arrays.rs"]
mod arrays;
#[path = "ih_aot_combined_restart/closure.rs"]
mod closure;
#[path = "ih_aot_combined_restart/indexed.rs"]
mod indexed;
#[path = "ih_aot_combined_restart/scale_seed.rs"]
mod scale_seed;

const MAPPED: [&str; 2] = ["child", "homeProbe"];
const DRIVERS: [&str; 7] = [
    "seed",
    "prefix",
    "fulfill",
    "reject",
    "finish",
    "observe",
    "mappedReopen",
];
const PROFILE: &str = "IH-AOT-NATIVE-COMBINED-SQLITE-1";
const USAGE: &str = "usage: ih_aot_combined_restart DB ATOMS BRANCH BEGIN END BINDING_SHA [EXACT_FUEL|grouped|staged SHORT_FUEL [EXACT_FUEL]|indexed BINDING_SHA [EXACT_FUEL]|(indexed-closure|projected-closure|proof-closure|collect-closure) BINDING_SHA SIZE [objects FILL_BINDING_SHA]|staged-live-closure BINDING_SHA SIZE objects FILL_BINDING_SHA maintenance MAINT_BINDING_SHA LIVE_BINDING_SHA [warm|SHORT_FUEL EXACT_FUEL|physical PREP_BINDING_SHA [prepare|prune|SHORT_FUEL EXACT_FUEL]]|pruning-closure BINDING_SHA SIZE objects FILL_BINDING_SHA maintenance MAINT_BINDING_SHA [(prune|drain) HEAD_HEX LIMIT]|resident-arrays BINDING_SHA|indexed-arrays BINDING_SHA|(projection-arrays|proof-arrays) BINDING_SHA [guest-only]]";
const RECORDS: usize = 5;
const BYTES: usize = 64;

const TAG: u32 = 7;
const SLOTS: u32 = 1_000_000;
const CHUNKS: usize = 256 * 1024 * 1024;
const FUNDED: u64 = 1_000_000;

fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize()
}

fn read_atom(path: &Path, remaining: &mut usize) -> Vec<u8> {
    let file =
        fs::File::open(path).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
    assert!(file.metadata().unwrap().is_file());
    let mut bytes = Vec::new();
    file.take((*remaining + 1) as u64)
        .read_to_end(&mut bytes)
        .unwrap();
    *remaining = remaining
        .checked_sub(bytes.len())
        .expect("cold artifact byte limit");
    bytes
}

#[cfg(feature = "publication-test-hooks")]
fn install_commit_exit_hook() {
    if let Some(phase) = env::var_os("IH_COMBINED_COMMIT_EXIT") {
        let hook: fn(bool) -> Result<(), ironhorse_snapshot::StoreError> = match phase.to_str() {
            Some("before") => |committed| {
                if !committed {
                    std::process::exit(81);
                }
                Ok(())
            },
            Some("after") => |committed| {
                if committed {
                    std::process::exit(82);
                }
                Ok(())
            },
            _ => panic!("unknown commit hook"),
        };
        ironhorse_store_sqlite::set_publication_test_hook(hook);
    }
}

fn delivery_limits(fuel: u64) -> DeliveryLimits {
    DeliveryLimits {
        fuel,
        max_output_records: RECORDS,
        max_output_bytes: BYTES,
    }
}

fn ceilings(machine: &mut Interp) {
    machine.set_slot_ceiling(SLOTS).unwrap();
    machine.set_chunk_ceiling(CHUNKS).unwrap();
}

fn fresh_machine(catalog: &NativeChildCatalog) -> Interp {
    let mut machine = Interp::new_native_child_delivery();
    ceilings(&mut machine);
    machine.install_native_child_delivery_emit(TAG).unwrap();
    machine.initialize_native_child_history(catalog).unwrap();
    machine
}

fn edge(machine: &Interp, owner: SlotIndex, name: &str) -> SlotIndex {
    match machine.snapshot_own_data_property(owner, name) {
        Some(Slot {
            kind: Kind::Reference,
            value: Payload::Reference(index),
            ..
        }) => index,
        _ => panic!("missing own data reference {name}"),
    }
}

fn bindings(path: &Path, trusted_digest: &str, wires: &[Vec<u8>]) -> Vec<Vec<u16>> {
    let mut budget = MAX_ARTIFACT_BYTES;
    let bytes = read_atom(path, &mut budget);
    assert_eq!(
        hex(&digest(&bytes)),
        trusted_digest,
        "trusted binding identity"
    );
    let mut records = bytes.as_slice();
    let mut bindings = Vec::with_capacity(wires.len());
    for wire in wires {
        let (identity, tail) = records.split_at(32);
        assert_eq!(digest(wire), identity, "trusted artifact identity");
        let (length, tail) = tail.split_at(4);
        let length = 2 * u32::from_be_bytes(length.try_into().unwrap()) as usize;
        let (source, tail) = tail.split_at(length);
        bindings.push(
            source
                .chunks_exact(2)
                .map(|bytes| u16::from_le_bytes(bytes.try_into().unwrap()))
                .collect(),
        );
        records = tail;
    }
    assert!(records.is_empty());
    bindings
}

fn phase_transaction(
    machine: &Interp,
    artifact: &VerifiedCombinedScript<'_>,
    frontier: usize,
    branch: &str,
) -> Vec<u8> {
    let root = machine.native_child_snapshot_root().unwrap();
    let first = edge(machine, root, "first");
    let second = edge(machine, root, "second");
    let first_home = machine.native_child_snapshot_environment(first, 1).unwrap();
    let second_home = machine
        .native_child_snapshot_environment(second, 2)
        .unwrap();
    assert_ne!(first_home, second_home);
    let saved = edge(machine, root, "saved");
    let result = edge(machine, saved, "result");
    assert_eq!(result, edge(machine, saved, "resultAlias"));
    let shared = edge(machine, saved, "shared");
    let isolated = edge(machine, saved, "isolated");
    let inc = edge(machine, shared, "inc");
    assert_eq!(inc, edge(machine, saved, "incAlias"));
    assert_ne!(inc, edge(machine, isolated, "inc"));
    let mut transaction = Vec::from(b"IHCR3");
    transaction.extend_from_slice(artifact.artifact_id());
    for index in [
        root,
        first,
        second,
        first_home,
        second_home,
        saved,
        result,
        shared,
        isolated,
        inc,
    ] {
        transaction.extend_from_slice(&index.0.to_be_bytes());
    }
    let mut shared_cells = None;
    for owner in [shared, isolated] {
        let mut method = |name| {
            let callable = edge(machine, owner, name);
            let (entry, cells) = machine
                .check_combined_callable(artifact, first, 1, callable, owner)
                .expect("verify restored mapped callable");
            transaction.extend_from_slice(&entry.to_be_bytes());
            for cell in &cells {
                transaction.extend_from_slice(&cell.0.to_be_bytes());
            }
            cells
        };
        let counter_cells = method("inc");
        assert_eq!(counter_cells.len(), 1);
        assert_eq!(counter_cells, method("read"));
        assert!(method("home").is_empty());
        if let Some(shared_cells) = shared_cells.replace(counter_cells.clone()) {
            assert_ne!(shared_cells, counter_cells);
        }
    }
    let cluster = machine.promise_cluster_snapshot();
    let promise = cluster
        .promises
        .iter()
        .find(|promise| promise.owner == result.0)
        .unwrap();
    if frontier >= 4 {
        assert!(cluster.async_instances.is_empty());
        let (state, value) = if branch == "fulfill" {
            (1, 21)
        } else {
            (2, 22)
        };
        assert_eq!(promise.state, state);
        assert_eq!(promise.result.value, Payload::Integer(value));
        transaction.push(state);
        return transaction;
    }
    let [activation] = &cluster.async_instances[..] else {
        panic!("expected one suspended activation");
    };
    assert_eq!(activation.result_promise, result.0);
    assert_eq!(promise.state, 0);
    assert_eq!(promise.reactions.len(), 1);
    let awaiters: Vec<_> = cluster
        .promises
        .iter()
        .filter(|promise| {
            promise
                .reactions
                .iter()
                .any(|reaction| reaction.kind == 3 && reaction.a == activation.owner)
        })
        .collect();
    let [awaited] = awaiters.as_slice() else {
        panic!("expected exactly one await reaction for the activation");
    };
    assert_eq!(awaited.state, 0);
    let resolver = edge(
        machine,
        saved,
        if frontier == 3 { "finish" } else { "fulfill" },
    );
    assert!(cluster
        .functions
        .iter()
        .any(|function| { function.function == resolver.0 && function.promise == awaited.owner }));
    let completion = match (frontier, branch) {
        (3, "fulfill") => AwaitCompletion::Return(Slot::integer(21)),
        (3, "reject") => AwaitCompletion::Throw(Slot::integer(22)),
        _ => AwaitCompletion::Normal,
    };
    let site = machine
        .check_combined_suspension(
            artifact,
            AwaitBinding {
                child: first,
                child_identity: 1,
                awaited_resolver: resolver,
                result_promise: result,
                completion,
            },
        )
        .expect("verify restored mapped suspension");
    transaction.extend_from_slice(&site.entry.to_be_bytes());
    let frame = &activation.frame;
    transaction.extend_from_slice(&activation.owner.to_be_bytes());
    transaction.extend_from_slice(&awaited.owner.to_be_bytes());
    transaction.extend_from_slice(&frame.cur_func.to_be_bytes());
    transaction.extend_from_slice(&frame.resume_pc.to_be_bytes());
    transaction
}

type Delivery<'a> = (&'a str, &'a [u8; 32], &'a DeliveryOutcome);

fn publication_request(
    before: &PublicationSnapshot,
    profile: PublicationProfile,
    first: usize,
    deliveries: &[Delivery<'_>],
    transaction: Vec<u8>,
) -> PublicationRequest {
    publication_request_with_ordinals(before, profile, first, deliveries, transaction, false)
}

fn publication_request_with_ordinals(
    before: &PublicationSnapshot,
    profile: PublicationProfile,
    first: usize,
    deliveries: &[Delivery<'_>],
    transaction: Vec<u8>,
    physical: bool,
) -> PublicationRequest {
    assert_eq!(before.frontier + 1, first as u64);
    let ordinal = first + deliveries.len() - 1;
    let mut input_bytes = Vec::new();
    let mut effects = Vec::new();
    for (offset, (_, artifact, outcome)) in deliveries.iter().enumerate() {
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        let input = first + offset;
        if physical {
            input_bytes.extend_from_slice(&(input as u64).to_be_bytes());
        } else {
            input_bytes.push(u8::try_from(input).unwrap());
        }
        input_bytes.extend_from_slice(*artifact);
        effects.extend(outcome.outputs.iter().map(|row| {
            assert_eq!(row.tag, TAG);
            Effect {
                tag: row.tag,
                bytes: row.bytes.clone(),
            }
        }));
    }
    PublicationRequest {
        expected: before.head,
        profile,
        id: if physical {
            closure::physical_publication_id(ordinal as u64)
        } else {
            [u8::try_from(ordinal).unwrap(); 16]
        },
        input_count: deliveries.len() as u64,
        input_digest: digest(&input_bytes),
        effects,
        transaction,
    }
}

fn report_publication(
    store: &dyn HeapStore,
    before: &PublicationSnapshot,
    after: &PublicationSnapshot,
    request: &PublicationRequest,
    first: usize,
    deliveries: &[Delivery<'_>],
) {
    let ordinal = first + deliveries.len() - 1;
    assert_eq!(after.frontier, ordinal as u64);
    assert_eq!(after.head.revision, before.head.revision + 1);
    assert_ne!(after.head, before.head);
    assert_eq!(after.transaction, request.transaction);
    assert_eq!(after.reconcile(request, true), Reconciliation::Committed);
    assert_eq!(
        after.pending.len(),
        before.pending.len() + usize::from(!request.effects.is_empty())
    );
    assert_eq!(after.pending[..before.pending.len()], before.pending);
    if !request.effects.is_empty() {
        let batch = after.pending.last().unwrap();
        assert_eq!(Some(batch.proof), after.last_proof);
        assert_eq!(batch.effects, request.effects);
    }
    if deliveries.len() > 1 {
        println!(
            "combined grouped publication before={} after={} inputs={} batches={}",
            before.frontier,
            after.frontier,
            request.input_count,
            after.pending.len(),
        );
    }
    let manifest = store.manifest().unwrap();
    let mut semantic = Sha256::new();
    for hash in store.small_section_hashes().unwrap() {
        semantic.update(&hash);
    }
    let sections = hex(&semantic.finalize());
    for (offset, (name, _, outcome)) in deliveries.iter().enumerate() {
        let receipt = outcome.receipt;
        let dispatches = outcome.dispatched;
        let effects: Vec<_> = outcome.outputs.iter().map(|row| &row.bytes).collect();
        let frontier = first + offset;
        println!(
            "combined {} raw={} whole={} remaining={} dispatches={dispatches} effects={effects:?} frontier={frontier} allocator={}/{}/{}/{} sections={sections}",
            name, receipt.raw, receipt.whole, receipt.remaining,
            manifest.slot_count, manifest.slot_live, manifest.chunk_len, manifest.free_len,
        );
    }
}

struct History<'v, 'w> {
    store: Box<dyn HeapStore>,
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    drivers: Vec<AuthorizedCombinedScript<'v, 'w>>,
}

impl History<'_, '_> {
    fn fresh(&mut self) -> StoreSession {
        let machine = fresh_machine(&self.catalog);
        begin_publication_store_session(
            machine,
            &self.signature,
            self.store.as_mut(),
            self.profile,
            b"",
        )
        .unwrap_or_else(|(_, error)| panic!("bootstrap combined publication: {error:?}"))
    }

    fn resume(
        &self,
        child: &VerifiedCombinedScript<'_>,
        frontier: usize,
        branch: &str,
    ) -> StoreSession {
        let metadata = self.store.read_publication_metadata(self.profile).unwrap();
        assert_eq!(metadata.frontier, frontier as u64);
        let mut session = resume_publication_at(self.store.as_ref(), &self.signature, &metadata)
            .expect("restore provisional combined history");
        let machine = session.machine_mut();
        machine
            .validate_native_child_history(&self.catalog)
            .unwrap();
        assert_eq!(machine.native_delivery_emit_tag(), Some(TAG));
        let transaction = phase_transaction(machine, child, frontier, branch);
        assert_eq!(transaction, metadata.transaction);
        ceilings(machine);
        println!("validated combined frontier={frontier}");
        session
    }

    fn deliver(
        &self,
        session: &mut StoreSession,
        input: usize,
        fuel: u64,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.drivers[input].run_child_delivery(
            session.machine_mut(),
            delivery_limits(fuel),
            self.catalog.clone(),
        )
    }

    fn replay_prefix(
        &self,
        session: &mut StoreSession,
        dispatch_ceiling: u64,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.drivers[1].run_child_delivery_controlled(
            session.machine_mut(),
            delivery_limits(FUNDED),
            DeliveryControl {
                max_dispatches: Some(dispatch_ceiling),
                ..DeliveryControl::default()
            },
            self.catalog.clone(),
        )
    }

    fn publish(
        &mut self,
        session: &mut StoreSession,
        first: usize,
        deliveries: &[(usize, DeliveryOutcome)],
        transaction: Vec<u8>,
    ) {
        let before = self.store.read_publication(self.profile).unwrap();
        let deliveries: Vec<_> = deliveries
            .iter()
            .map(|(input, outcome)| {
                (
                    DRIVERS[*input],
                    self.drivers[*input].verified().artifact_id(),
                    outcome,
                )
            })
            .collect();
        let request = publication_request(&before, self.profile, first, &deliveries, transaction);
        let ordinal = first + deliveries.len() - 1;
        session.set_cranks(ordinal as u64);
        #[cfg(feature = "publication-test-hooks")]
        if deliveries.len() == 2 {
            install_commit_exit_hook();
        }
        checkpoint_publication_to_store(session, &self.signature, self.store.as_mut(), &request)
            .expect("publish combined delivery");
        let after = self.store.read_publication(self.profile).unwrap();
        report_publication(
            self.store.as_ref(),
            &before,
            &after,
            &request,
            first,
            &deliveries,
        );
    }

    fn grouped(
        &mut self,
        mut session: StoreSession,
        child: &VerifiedCombinedScript<'_>,
        settle: usize,
        branch: &str,
        recovery: Option<RecoveryBudget>,
    ) -> StoreSession {
        let before = self.store.read_publication(self.profile).unwrap();
        assert_eq!(before.frontier, 1);
        let manifest = self.store.manifest().unwrap();
        let sections = self.store.small_section_hashes().unwrap();
        let assert_seed_published = |history: &Self| {
            assert_eq!(
                history.store.read_publication(history.profile).unwrap(),
                before
            );
            assert_eq!(history.store.manifest().unwrap(), manifest);
            assert_eq!(history.store.small_section_hashes().unwrap(), sections);
        };

        let prefix = self.deliver(&mut session, 1, FUNDED).expect("stage prefix");
        let prefix_transaction = phase_transaction(session.machine(), child, 2, branch);
        assert_seed_published(self);

        let prefix = if let Some(RecoveryBudget { short_fuel, .. }) = recovery {
            let machine = session.machine();
            let root = machine.native_child_snapshot_root().unwrap();
            let first = edge(machine, root, "first");
            let home = machine.native_child_snapshot_environment(first, 1).unwrap();
            assert!(machine
                .snapshot_own_data_property(home, "witness")
                .is_none());
            let shared = edge(machine, edge(machine, root, "saved"), "shared");
            let (_, cells) = machine
                .check_combined_callable(child, first, 1, edge(machine, shared, "read"), shared)
                .unwrap();
            let [cell] = cells[..] else {
                panic!("expected one shared counter cell");
            };
            assert_eq!(machine.slots().get(cell).value, Payload::Integer(1));
            let dispatch_start = machine.dispatch_count();
            let result = self.deliver(&mut session, settle, short_fuel);
            let failed_dispatch = session.machine().dispatch_count() - dispatch_start;
            assert!(
                matches!(&result,
                    Err(DeliveryError::Fuel {
                        attempted_raw: Some(attempted_raw),
                        attempted_whole: Some(attempted_whole),
                        last_settled_raw,
                    }) if *attempted_whole > short_fuel && last_settled_raw < attempted_raw
                ),
                "{result:?}"
            );
            // The staged VM entered the mapped reaction, before the pending
            // completion in finally could become the next restart frontier.
            let machine = session.machine();
            assert_eq!(machine.slots().get(cell).value, Payload::Integer(2));
            if branch == "fulfill" {
                assert_eq!(
                    machine
                        .snapshot_own_data_property(home, "witness")
                        .unwrap()
                        .value,
                    Payload::Integer(2)
                );
            }
            drop(session);
            assert_seed_published(self);
            println!("combined staged failure dispatch={failed_dispatch}");
            println!("combined staged refusal {result:?}");
            if env::var_os("IH_COMBINED_STAGED_PAUSE").is_some_and(|value| value == "1") {
                io::stdout().flush().unwrap();
                let mut line = String::new();
                io::stdin().read_line(&mut line).unwrap();
                assert_eq!(line, "\n", "expected staged retry signal");
            }

            // A lower replay ceiling must stop in private and leave the seed
            // available for a fresh, fully bounded attempt.
            let mut short_replay = self.resume(child, 1, branch);
            let dispatch_ceiling = prefix.dispatched.checked_sub(1).unwrap();
            let short_result = self.replay_prefix(&mut short_replay, dispatch_ceiling);
            assert_eq!(
                short_result,
                Err(DeliveryError::DispatchLimit {
                    dispatched: dispatch_ceiling
                })
            );
            drop(short_replay);
            assert_seed_published(self);

            session = self.resume(child, 1, branch);
            let machine = session.machine();
            let root = machine.native_child_snapshot_root().unwrap();
            let first = edge(machine, root, "first");
            let home = machine.native_child_snapshot_environment(first, 1).unwrap();
            assert!(machine.snapshot_own_data_property(root, "prefix").is_none());
            assert!(machine
                .snapshot_own_data_property(home, "witness")
                .is_none());
            let replay = self
                .replay_prefix(&mut session, prefix.dispatched)
                .expect("replay staged prefix");
            assert_eq!(replay, prefix);
            assert_eq!(
                phase_transaction(session.machine(), child, 2, branch),
                prefix_transaction
            );
            assert_seed_published(self);
            println!("combined replayed prefix frontier=1");
            replay
        } else {
            prefix
        };

        let exact = recovery.and_then(|budget| budget.exact);
        let settled = self
            .deliver(&mut session, settle, exact.unwrap_or(FUNDED))
            .expect("settle await");
        if exact.is_some() {
            assert_eq!(settled.receipt.remaining, 0);
        }
        let transaction = phase_transaction(session.machine(), child, 3, branch);
        assert_seed_published(self);
        self.publish(
            &mut session,
            2,
            &[(1, prefix), (settle, settled)],
            transaction,
        );
        session
    }
}

#[derive(Clone, Copy)]
struct RecoveryBudget {
    short_fuel: u64,
    exact: Option<u64>,
}

enum Trial {
    Ordinary(Option<u64>),
    Grouped(Option<RecoveryBudget>),
}

fn authorize_roots<'v, 'w>(
    verified: &'v [VerifiedCombinedScript<'w>],
    sources: &[Vec<u16>],
) -> Vec<AuthorizedCombinedScript<'v, 'w>> {
    assert_eq!(verified.len(), sources.len());
    verified
        .iter()
        .zip(sources)
        .map(|(script, source)| {
            script
                .authorize_root(
                    &SourceBinding {
                        artifact_id: *script.artifact_id(),
                        context: TRUSTED_SCRIPT_CONTEXT,
                        entry: 0,
                        source,
                    },
                    source,
                )
                .expect("authorize combined driver source")
        })
        .collect()
}

fn base_profile(domain: &str, catalog: &NativeChildCatalog) -> Sha256 {
    let mut profile = Sha256::new();
    profile.update(domain.as_bytes());
    profile.update(&Interp::boot_fingerprint());
    profile.update(&ironhorse_vm::cost_table::digest());
    profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
    profile.update(&catalog.digest());
    profile.update(&TAG.to_be_bytes());
    profile.update(&SLOTS.to_be_bytes());
    profile.update(&(CHUNKS as u64).to_be_bytes());
    profile.update(&(RECORDS as u64).to_be_bytes());
    profile.update(&(BYTES as u64).to_be_bytes());
    profile
}

fn run(db: &Path, directory: &Path, rest: &[OsString]) {
    let [branch, begin, end, trust, retry @ ..] = rest else {
        panic!("{USAGE}");
    };
    let array = match retry {
        [mode, binding, tail @ ..] => mode.to_str().and_then(arrays::Layout::parse).map(|layout| {
            let probe = match tail {
                [] => true,
                [option]
                    if matches!(
                        layout,
                        arrays::Layout::Projection | arrays::Layout::OwnerProof
                    ) && option == "guest-only" =>
                {
                    false
                }
                _ => panic!("{USAGE}"),
            };
            (layout, binding.to_str().unwrap(), probe)
        }),
        _ => None,
    };
    let retry = if array.is_some() { &[][..] } else { retry };
    let closure = match retry {
        [mode, binding, size, options @ ..] => {
            mode.to_str().and_then(closure::Mode::parse).map(|mode| {
                let (object_trust, maintenance, live) = match options {
                    [] => (None, None, None),
                    [shape, trust] if shape == "objects" => {
                        (Some(trust.to_str().unwrap()), None, None)
                    }
                    [shape, trust, option, binding, live, fuel @ ..]
                        if mode == closure::Mode::StagedLive
                            && shape == "objects"
                            && option == "maintenance" =>
                    {
                        (
                            Some(trust.to_str().unwrap()),
                            Some(closure::Maintenance {
                                trust: binding.to_str().unwrap(),
                                prune: None,
                            }),
                            Some(closure::StagedLive::parse(live.to_str().unwrap(), fuel)),
                        )
                    }
                    [shape, trust, option, binding, prune @ ..]
                        if mode == closure::Mode::Pruning
                            && shape == "objects"
                            && option == "maintenance" =>
                    {
                        let prune = match prune {
                            [] => None,
                            [option, head, limit] if option == "prune" || option == "drain" => {
                                Some((
                                    head.to_str().unwrap(),
                                    limit.to_str().unwrap().parse().unwrap(),
                                    option == "drain",
                                ))
                            }
                            _ => panic!("{USAGE}"),
                        };
                        (
                            Some(trust.to_str().unwrap()),
                            Some(closure::Maintenance {
                                trust: binding.to_str().unwrap(),
                                prune,
                            }),
                            None,
                        )
                    }
                    _ => panic!("{USAGE}"),
                };
                assert_eq!(
                    matches!(mode, closure::Mode::Pruning | closure::Mode::StagedLive),
                    maintenance.is_some(),
                    "{USAGE}"
                );
                (binding, size, object_trust, mode, maintenance, live)
            })
        }
        _ => None,
    };
    let retry = if closure.is_some() { &[][..] } else { retry };
    let (indexed, retry) = match retry {
        [mode, binding, exact @ ..] if mode == "indexed" => (Some((binding, exact)), &[][..]),
        _ => (None, retry),
    };
    let branch = branch.to_str().unwrap();
    if closure.is_some_and(|(_, _, _, _, _, live)| live.is_some()) {
        assert_eq!(
            branch, "fulfill",
            "staged live fixture only admits fulfillment"
        );
    }
    let settle = match branch {
        "fulfill" => 2,
        "reject" => 3,
        _ => panic!("unknown branch"),
    };
    let begin: usize = begin.to_str().unwrap().parse().unwrap();
    let end: usize = end.to_str().unwrap().parse().unwrap();
    let limit = if array.is_some() {
        arrays::END
    } else if let Some((_, _, _, mode, _, _)) = closure {
        mode.end()
    } else if indexed.is_some() {
        indexed::END
    } else {
        6
    };
    assert!(begin <= end && end <= limit);
    let fuel = |argument: &OsString| argument.to_str().unwrap().parse::<u64>().unwrap();
    let trial = match retry {
        [] => Trial::Ordinary(None),
        [mode] if mode == "grouped" => Trial::Grouped(None),
        [mode, short, exact @ ..] if mode == "staged" => {
            let exact = match exact {
                [] => None,
                [exact] => Some(fuel(exact)),
                _ => panic!("expected staged SHORT_FUEL [EXACT_FUEL]"),
            };
            Trial::Grouped(Some(RecoveryBudget {
                short_fuel: fuel(short),
                exact,
            }))
        }
        [exact] => Trial::Ordinary(Some(fuel(exact))),
        _ => panic!("expected an exact retry budget, grouped, or staged SHORT_FUEL [EXACT_FUEL]"),
    };
    let exact = match trial {
        Trial::Ordinary(exact) => {
            assert!(exact.is_none() || (begin == 2 && end >= 3));
            exact
        }
        Trial::Grouped(_) => {
            assert!(begin <= 1 && end >= 3);
            None
        }
    };
    let mut remaining = MAX_ARTIFACT_BYTES;
    let wires: Vec<_> = MAPPED
        .iter()
        .chain(&DRIVERS)
        .map(|name| read_atom(&directory.join(format!("{name}.aot")), &mut remaining))
        .collect();
    let sources = bindings(
        &directory.join("bindings.bin"),
        trust.to_str().unwrap(),
        &wires,
    );
    let (mapped, roots) = wires.split_at(MAPPED.len());
    let (mapped_sources, root_sources) = sources.split_at(MAPPED.len());
    let maintenance_atoms = closure
        .and_then(|(_, _, _, _, maintenance, _)| maintenance)
        .map(|options| closure::MaintenanceAtoms::load(directory, options.trust, &mut remaining));
    let mut mapped: Vec<_> = mapped
        .iter()
        .zip(mapped_sources)
        .map(|(wire, source)| ChildCatalogArtifact {
            wire,
            binding: SourceBinding {
                artifact_id: digest(wire),
                context: MAPPED_SCRIPT_CONTEXT,
                entry: 0,
                source,
            },
        })
        .collect();
    if let Some(atoms) = &maintenance_atoms {
        mapped.push(atoms.mapped());
    }
    let grants: Vec<_> = mapped
        .iter()
        .map(|input| ChildGrant {
            child: 1,
            artifact_id: input.binding.artifact_id,
        })
        .collect();
    let mut budget = ColdVerificationBudget::default();
    let child = budget
        .verify_combined_script(mapped[0].wire)
        .expect("verify mapped async artifact");
    let catalog = Rc::new(
        NativeChildCatalog::new_combined_with_budget(&mapped, &grants, &mut budget)
            .expect("verify combined child catalog"),
    );
    if let Some((layout, trust, probe)) = array {
        arrays::run(
            arrays::Run {
                db,
                directory,
                trust,
                layout,
                probe,
                begin,
                end,
            },
            &mut remaining,
            budget,
            catalog,
        );
        return;
    }
    let verified: Vec<_> = roots
        .iter()
        .zip(DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let drivers = authorize_roots(&verified, root_sources);
    if let Some((trust, size, object_trust, mode, maintenance, live)) = closure {
        println!(
            "closure mapped-artifact eager={} bytes={}",
            MAPPED[1],
            mapped[1].wire.len(),
        );
        closure::run(
            closure::Run {
                db,
                directory,
                trust: trust.to_str().unwrap(),
                object_trust,
                mode,
                maintenance: maintenance.zip(maintenance_atoms.as_ref()),
                live,
                size: size.to_str().unwrap().parse().unwrap(),
                begin,
                end,
            },
            &mut remaining,
            budget,
            catalog,
            &child,
            &drivers,
        );
        return;
    }
    if let Some((trust, exact)) = indexed {
        let exact = match exact {
            [] => None,
            [exact] => Some(fuel(exact)),
            _ => panic!("expected indexed BINDING_SHA [EXACT_FUEL]"),
        };
        assert!(exact.is_none() || (begin == 2 && end >= 3));
        indexed::run(
            indexed::Run {
                db,
                directory,
                trust: trust.to_str().unwrap(),
                branch,
                begin,
                end,
                exact,
            },
            &mut remaining,
            budget,
            catalog,
            &child,
            &drivers,
        );
        return;
    }
    let mut profile = base_profile(PROFILE, &catalog);
    for driver in &drivers {
        profile.update(driver.verified().artifact_id());
    }
    let profile = profile.finalize();
    let signature = Signature::new(format!("{PROFILE}/{}", hex(&profile)));
    let memory = db == Path::new(":memory:");
    if begin != 0 {
        assert!(!memory && db.is_file(), "resume needs an existing store");
    }
    let store: Box<dyn HeapStore> = if memory {
        Box::new(MemoryStore::default())
    } else {
        Box::new(SqliteHeapStore::open_publication(db, profile).unwrap())
    };
    let mut history = History {
        store,
        profile,
        signature,
        catalog,
        drivers,
    };
    let mut session = if begin == 0 {
        history.fresh()
    } else {
        history.resume(&child, begin, branch)
    };
    if let Some(exact) = exact {
        let before = history.store.read_publication(profile).unwrap();
        let manifest = history.store.manifest().unwrap();
        let sections = history.store.small_section_hashes().unwrap();
        let result = history.deliver(&mut session, settle, exact.checked_sub(1).unwrap());
        assert!(
            matches!(&result,
                Err(DeliveryError::Fuel {
                    attempted_raw: Some(attempted_raw),
                    attempted_whole: Some(attempted_whole),
                    last_settled_raw,
                }) if *attempted_whole == exact && last_settled_raw < attempted_raw
            ),
            "{result:?}"
        );
        drop(session);
        assert_eq!(history.store.read_publication(profile).unwrap(), before);
        assert_eq!(history.store.manifest().unwrap(), manifest);
        assert_eq!(history.store.small_section_hashes().unwrap(), sections);
        println!("combined short refusal {result:?}");
        session = history.resume(&child, begin, branch);
    }
    let mut next = begin;
    let inputs = [0, 1, settle, 4, 5, 6];
    while next < end {
        let index = next;
        if let (1, Trial::Grouped(short)) = (index, &trial) {
            session = history.grouped(session, &child, settle, branch, *short);
            next = 3;
            if memory {
                drop(session);
                session = history.resume(&child, next, branch);
            }
            continue;
        }
        let input = inputs[index];
        let budget = if index == 2 {
            exact.unwrap_or(FUNDED)
        } else {
            FUNDED
        };
        let outcome = history
            .deliver(&mut session, input, budget)
            .unwrap_or_else(|error| panic!("combined {}: {error:?}", DRIVERS[input]));
        if index == 2 && exact.is_some() {
            assert_eq!(outcome.receipt.remaining, 0);
        }
        let transaction = phase_transaction(session.machine(), &child, index + 1, branch);
        history.publish(&mut session, index + 1, &[(input, outcome)], transaction);
        next += 1;
        if memory {
            drop(session);
            session = history.resume(&child, index + 1, branch);
        }
    }
}

fn export_fixture_arrays(store: &dyn ironhorse_snapshot::HeapStore, db: &Path) {
    use ironhorse_snapshot::store_sections::{split_small_state, SmallSection};
    let small = store
        .read_small_state()
        .expect("export canonical small state");
    let sections = split_small_state(&small).expect("split canonical small state");
    let arrays = sections[SmallSection::Arrays.id() as usize];
    std::fs::write(db.with_extension("canonical.arry"), arrays).expect("export canonical ARRY");
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [_, _, ..] = &args[..] else {
        panic!("{USAGE}");
    };
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let [db, directory, rest @ ..] = &args[..] else {
                unreachable!()
            };
            run(Path::new(db), Path::new(directory), rest);
        })
        .unwrap()
        .join()
        .unwrap();
}
