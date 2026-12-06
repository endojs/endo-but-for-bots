//! Consumer for the frozen pending-finally publication history.
#![forbid(unsafe_code)]
use ironhorse_snapshot::{
    machine::{
        begin_publication_store_session, checkpoint_publication_to_store, resume_publication_at,
        StoreSession,
    },
    publication::{Effect, PublicationProfile, PublicationRequest},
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
    DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryOutcome, Interp, Kind, Payload,
    Slot, SlotIndex,
};
use std::{env, ffi::OsString, fs, io::Read, path::Path, rc::Rc};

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

fn ceilings(machine: &mut Interp) {
    machine.set_slot_ceiling(SLOTS).unwrap();
    machine.set_chunk_ceiling(CHUNKS).unwrap();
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

fn bindings(directory: &Path, trusted_digest: &str, wires: &[Vec<u8>]) -> Vec<Vec<u16>> {
    let mut budget = MAX_ARTIFACT_BYTES;
    let bytes = read_atom(&directory.join("bindings.bin"), &mut budget);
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

struct History<'v, 'w> {
    store: Box<dyn HeapStore>,
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    drivers: Vec<AuthorizedCombinedScript<'v, 'w>>,
}

impl History<'_, '_> {
    fn fresh(&mut self) -> StoreSession {
        let mut machine = Interp::new_native_child_delivery();
        ceilings(&mut machine);
        machine.install_native_child_delivery_emit(TAG).unwrap();
        machine
            .initialize_native_child_history(&self.catalog)
            .unwrap();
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
            DeliveryLimits {
                fuel,
                max_output_records: RECORDS,
                max_output_bytes: BYTES,
            },
            self.catalog.clone(),
        )
    }

    fn publish(
        &mut self,
        session: &mut StoreSession,
        input: usize,
        ordinal: usize,
        outcome: DeliveryOutcome,
        transaction: Vec<u8>,
    ) {
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        let before = self.store.read_publication(self.profile).unwrap();
        assert_eq!(before.frontier + 1, ordinal as u64);
        let effects: Vec<_> = outcome
            .outputs
            .into_iter()
            .map(|row| Effect {
                tag: row.tag,
                bytes: row.bytes,
            })
            .collect();
        let receipt = outcome.receipt;
        let dispatches = outcome.dispatched;
        let driver = &self.drivers[input];
        let sequence = u8::try_from(ordinal).unwrap();
        let request = PublicationRequest {
            expected: before.head,
            profile: self.profile,
            id: [sequence; 16],
            input_count: 1,
            input_digest: digest(&[&[sequence][..], driver.verified().artifact_id()].concat()),
            effects,
            transaction,
        };
        session.set_cranks(ordinal as u64);
        checkpoint_publication_to_store(session, &self.signature, self.store.as_mut(), &request)
            .expect("publish combined delivery");
        let after = self.store.read_publication(self.profile).unwrap();
        assert_eq!(after.frontier, ordinal as u64);
        assert_ne!(after.head, before.head);
        assert_eq!(after.transaction, request.transaction);
        assert_eq!(after.pending.len(), before.pending.len() + 1);
        assert_eq!(after.pending[..before.pending.len()], before.pending);
        assert_eq!(after.pending.last().unwrap().effects, request.effects);
        let effects: Vec<_> = request
            .effects
            .into_iter()
            .map(|effect| {
                assert_eq!(effect.tag, TAG);
                effect.bytes
            })
            .collect();
        let manifest = self.store.manifest().unwrap();
        let mut semantic = Sha256::new();
        for hash in self.store.small_section_hashes().unwrap() {
            semantic.update(&hash);
        }
        println!(
            "combined {} raw={} whole={} remaining={} dispatches={dispatches} effects={effects:?} frontier={ordinal} allocator={}/{}/{}/{} sections={}",
            DRIVERS[input], receipt.raw, receipt.whole, receipt.remaining,
            manifest.slot_count, manifest.slot_live, manifest.chunk_len, manifest.free_len, hex(&semantic.finalize()),
        );
    }
}

fn run(db: &Path, directory: &Path, rest: &[OsString]) {
    let [branch, begin, end, trust, retry @ ..] = rest else {
        panic!("usage: ih_aot_combined_restart DB ATOMS BRANCH BEGIN END BINDING_SHA [EXACT_FUEL]");
    };
    let branch = branch.to_str().unwrap();
    let settle = match branch {
        "fulfill" => 2,
        "reject" => 3,
        _ => panic!("unknown branch"),
    };
    let begin: usize = begin.to_str().unwrap().parse().unwrap();
    let end: usize = end.to_str().unwrap().parse().unwrap();
    assert!(begin <= end && end <= 6);
    let exact: Option<u64> = match retry {
        [] => None,
        [exact] => Some(exact.to_str().unwrap().parse().unwrap()),
        _ => panic!("expected only an exact funded retry budget"),
    };
    assert!(exact.is_none() || (begin == 2 && end >= 3));
    let mut remaining = MAX_ARTIFACT_BYTES;
    let wires: Vec<_> = MAPPED
        .iter()
        .chain(&DRIVERS)
        .map(|name| read_atom(&directory.join(format!("{name}.aot")), &mut remaining))
        .collect();
    let sources = bindings(directory, trust.to_str().unwrap(), &wires);
    let (mapped, roots) = wires.split_at(MAPPED.len());
    let (mapped_sources, root_sources) = sources.split_at(MAPPED.len());
    let mapped: Vec<_> = mapped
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
    let verified: Vec<_> = roots
        .iter()
        .zip(DRIVERS)
        .map(|(wire, name)| {
            budget
                .verify_combined_script(wire)
                .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
        })
        .collect();
    let drivers: Vec<_> = verified
        .iter()
        .zip(root_sources)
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
        .collect();
    let mut profile = Sha256::new();
    profile.update(PROFILE.as_bytes());
    profile.update(&Interp::boot_fingerprint());
    profile.update(&ironhorse_vm::cost_table::digest());
    profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
    profile.update(&catalog.digest());
    profile.update(&TAG.to_be_bytes());
    profile.update(&SLOTS.to_be_bytes());
    profile.update(&(CHUNKS as u64).to_be_bytes());
    profile.update(&(RECORDS as u64).to_be_bytes());
    profile.update(&(BYTES as u64).to_be_bytes());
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
    for (index, input) in [0, 1, settle, 4, 5, 6]
        .into_iter()
        .enumerate()
        .take(end)
        .skip(begin)
    {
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
        history.publish(&mut session, input, index + 1, outcome, transaction);
        if memory {
            drop(session);
            session = history.resume(&child, index + 1, branch);
        }
    }
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [_, _, ..] = &args[..] else {
        panic!("usage: ih_aot_combined_restart DB ATOMS BRANCH BEGIN END BINDING_SHA [EXACT_FUEL]");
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
