//! Compiler-free SQLite witness for synchronous guest Compartment delivery.
#![forbid(unsafe_code)]

use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

use ironhorse_snapshot::{
    closure_checkpoint::collect_child_callables,
    machine::{
        begin_publication_store_session, checkpoint_publication_to_store, resume_publication_at,
        StoreSession,
    },
    publication::{Effect, PublicationProfile, PublicationRequest},
    store::HeapStore,
    Signature,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    aot::{
        AuthorizedRootDriver, ChildCatalogArtifact, ChildGrant, ColdVerificationBudget,
        NativeChildCatalog, SourceBinding, VerifiedRootedScript, MAPPED_SCRIPT_CONTEXT,
        MAX_ARTIFACT_BYTES, TRUSTED_SCRIPT_CONTEXT,
    },
    sha256::{hex, Sha256},
    DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryOutcome, Interp, Kind, Payload,
    Slot, SlotIndex,
};

const TAG: u32 = 7;
const SLOTS: u32 = 1_000_000;
const CHUNKS: usize = 256 * 1024 * 1024;
const FUNDED: u64 = 1_000_000;
const SEED_EFFECTS: &[&[u8]] = &[&[7, 1, 1, 1, 12, 90, 40, 1]];
const INVOKE_EFFECTS: &[&[u8]] = &[&[1, 1, 1, 1], &[7, 14, 14, 8, 15, 14, 8, 13, 90, 40, 1]];
const REFUSAL_EFFECTS: &[&[u8]] = &[&[1, 2, 1, 2, 1, 1, 1, 0, 3]];
const AUTHORITY_EFFECTS: &[&[u8]] = &[&[1, 1, 1, 7, 1, 1, 1, 1, 2, 1, 3]];
const INVOKE_RAW: u64 = 24_684_648;
const INVOKE_WHOLE: u64 = 376;
const INVOKE_DISPATCHES: u64 = 347;
const SECOND_EFFECTS: &[&[u8]] = &[&[7, 90]];
const FIXTURE: &[(&str, &str, &str)] = &[
    (
        "home",
        "65ce398083f0e9344fc289c3f7d27f464aea2d2ececda9662fe9760dd1396a77",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/home.js"
        ),
    ),
    (
        "install",
        "b5950c05fec009b482de454f8cbfc8388269b7bbf32072beacc20cf4fc47db3b",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/install.js"
        ),
    ),
    (
        "lexical",
        "409991d8c9b57c6dac574a697f778c79a70359bfaa0af3f453cbc2c77c19420f",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/lexical.js"
        ),
    ),
];

const ROOTS: &[(&str, &str, &str)] = &[
    (
        "authority",
        "439ac70bb4a02fa8c82e7b3606b6bada1a0be2f2d9cb17f5bd2feeef0d233026",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/authority.js"
        ),
    ),
    (
        "seed",
        "f7e2b42808eb1503f9ac3b90d672e3ad1b73c2cc0b40149e44f913343992688b",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/seed.js"
        ),
    ),
    (
        "invoke",
        "7d4e4d0889909b2ec3aa9efa9215fee9ff6ab562cf075ff88782f05fdc865f9c",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/invoke.js"
        ),
    ),
    (
        "refusals",
        "ddbb2b47580860f6eb999d23b4a2ba93a1e51ab20e0823c828266dcdda4848dc",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/refusals.js"
        ),
    ),
    (
        "second",
        "8bb7894222bb076f15a5600e5ff6c4df799dc9e4a3d44f721b0903f72b121016",
        include_str!(
            "../../../../engine/targets/native/fixtures/native-aot-child-delivery/second.js"
        ),
    ),
];

fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize()
}

fn read_atom(path: &Path, remaining_bytes: &mut usize) -> Vec<u8> {
    let file = fs::File::open(path).unwrap_or_else(|err| panic!("open {}: {err}", path.display()));
    assert!(file.metadata().unwrap().is_file());
    let mut bytes = Vec::new();
    file.take((*remaining_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .unwrap();
    *remaining_bytes = remaining_bytes
        .checked_sub(bytes.len())
        .expect("cold artifact byte limit");
    bytes
}

fn check_outcome(name: &str, outcome: &DeliveryOutcome, expected: &[&[u8]]) {
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    let effects: Vec<_> = outcome
        .outputs
        .iter()
        .map(|output| (output.tag, output.bytes.as_slice()))
        .collect();
    assert_eq!(
        effects,
        expected
            .iter()
            .map(|bytes| (TAG, *bytes))
            .collect::<Vec<_>>()
    );
    println!(
        "{name} raw={} whole={} dispatches={} effects={effects:?}",
        outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched
    );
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

fn binding(machine: &Interp, artifact: &VerifiedRootedScript<'_>) -> Vec<u8> {
    let root = machine
        .native_child_snapshot_root()
        .expect("native child root");
    let child1 = edge(machine, root, "child1");
    let child2 = edge(machine, root, "child2");
    let global1 = machine
        .native_child_snapshot_environment(child1, 1)
        .expect("child 1 association");
    let global2 = machine
        .native_child_snapshot_environment(child2, 2)
        .expect("child 2 association");
    assert_ne!(global1, global2);
    let (rows, work) =
        collect_child_callables(machine, artifact, child1, 1).expect("mapped callable binding");
    println!("mapped binding work {work:?}");
    let first = edge(machine, root, "first");
    let second = edge(machine, root, "second");
    let alias = edge(machine, root, "alias");
    let first_bump = edge(machine, first, "bump");
    let first_read = edge(machine, first, "read");
    let second_bump = edge(machine, second, "bump");
    let second_read = edge(machine, second, "read");
    assert_eq!(alias, first_bump);
    assert_ne!(first, second);
    let lookup = |owner: SlotIndex| rows.iter().find(|row| row.owner == owner.0).unwrap();
    let bump1 = lookup(first_bump);
    let read1 = lookup(first_read);
    let bump2 = lookup(second_bump);
    let read2 = lookup(second_read);
    assert_ne!(bump1.entry.index, read1.entry.index);
    assert_eq!(bump1.entry.index, bump2.entry.index);
    assert_eq!(read1.entry.index, read2.entry.index);
    assert_eq!(bump1.entry.parent, read1.entry.parent);
    assert_eq!(bump1.cells.len(), 1);
    assert_eq!(bump2.cells.len(), 1);
    assert_eq!(bump1.cells, read1.cells);
    assert_eq!(bump2.cells, read2.cells);
    assert_ne!(bump1.cells, bump2.cells);
    assert!(bump1.entry.captures().eq(read1.entry.captures()));
    let mut encoded = Vec::from(b"IHCD1");
    encoded.extend_from_slice(artifact.artifact_id());
    for index in [
        root,
        child1,
        child2,
        global1,
        global2,
        first,
        second,
        alias,
        first_bump,
        first_read,
        second_bump,
        second_read,
    ] {
        encoded.extend_from_slice(&index.0.to_be_bytes());
    }
    for row in rows {
        encoded.extend_from_slice(&row.owner.to_be_bytes());
        encoded.extend_from_slice(&row.environment.to_be_bytes());
        encoded.extend_from_slice(&row.home.to_be_bytes());
        encoded.extend_from_slice(&row.entry.index.to_be_bytes());
        encoded.extend_from_slice(&(row.cells.len() as u16).to_be_bytes());
        for cell in row.cells {
            encoded.extend_from_slice(&cell.0.to_be_bytes());
        }
    }
    encoded
}

struct History<'verified, 'wire> {
    store: SqliteHeapStore,
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    roots: Vec<(&'static str, AuthorizedRootDriver<'verified, 'wire>)>,
}

impl<'verified, 'wire> History<'verified, 'wire> {
    fn open(
        path: &Path,
        catalog: Rc<NativeChildCatalog>,
        roots: Vec<(&'static str, AuthorizedRootDriver<'verified, 'wire>)>,
    ) -> Self {
        let mut profile = Sha256::new();
        profile.update(b"IH-AOT-NATIVE-CHILD-SQLITE-2");
        profile.update(&Interp::boot_fingerprint());
        profile.update(&ironhorse_vm::cost_table::digest());
        profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
        profile.update(&catalog.digest());
        profile.update(&TAG.to_be_bytes());
        profile.update(&SLOTS.to_be_bytes());
        profile.update(&(CHUNKS as u64).to_be_bytes());
        profile.update(&[4, 64]);
        for (name, driver) in &roots {
            profile.update(&(name.len() as u16).to_be_bytes());
            profile.update(name.as_bytes());
            profile.update(driver.verified().artifact_id());
        }
        let profile = profile.finalize();
        let signature = Signature::new(format!("IH-AOT-NATIVE-CHILD-SQLITE-2/{}", hex(&profile)));
        let store = SqliteHeapStore::open_publication(path, profile).expect("open child history");
        Self {
            store,
            profile,
            signature,
            catalog,
            roots,
        }
    }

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
            &mut self.store,
            self.profile,
            b"",
        )
        .unwrap_or_else(|(_, err)| panic!("bootstrap child history: {err:?}"))
    }

    fn resume(&self, artifact: &VerifiedRootedScript<'_>, frontier: u64) -> StoreSession {
        let checkpoint = self.store.read_publication_metadata(self.profile).unwrap();
        assert_eq!(checkpoint.frontier, frontier);
        let mut session = resume_publication_at(&self.store, &self.signature, &checkpoint)
            .expect("restore provisional child history");
        session
            .machine()
            .validate_native_child_history(&self.catalog)
            .expect("restore catalog");
        assert_eq!(session.machine().native_delivery_emit_tag(), Some(TAG));
        assert_eq!(binding(session.machine(), artifact), checkpoint.transaction);
        ceilings(session.machine_mut());
        println!("validated frontier={frontier}");
        session
    }

    fn deliver(
        &self,
        session: &mut StoreSession,
        name: &str,
        fuel: u64,
    ) -> Result<DeliveryOutcome, DeliveryError> {
        self.root(name).run_child_delivery(
            session.machine_mut(),
            DeliveryLimits {
                fuel,
                max_output_records: 4,
                max_output_bytes: 64,
            },
            self.catalog.clone(),
        )
    }

    fn root(&self, name: &str) -> &AuthorizedRootDriver<'verified, 'wire> {
        &self
            .roots
            .iter()
            .find(|(entry, _)| *entry == name)
            .unwrap()
            .1
    }

    fn publish(
        &mut self,
        session: &mut StoreSession,
        ordinal: u8,
        input: &str,
        outcome: DeliveryOutcome,
        transaction: Vec<u8>,
    ) {
        let current = self.store.read_publication(self.profile).unwrap();
        let artifact_id = self.root(input).verified().artifact_id();
        assert_eq!(current.frontier + 1, u64::from(ordinal));
        let effects = outcome
            .outputs
            .into_iter()
            .map(|row| Effect {
                tag: row.tag,
                bytes: row.bytes,
            })
            .collect();
        let request = PublicationRequest {
            expected: current.head,
            profile: self.profile,
            id: [ordinal; 16],
            input_count: 1,
            input_digest: digest(&[&[ordinal][..], artifact_id].concat()),
            effects,
            transaction,
        };
        session.set_cranks(u64::from(ordinal));
        checkpoint_publication_to_store(session, &self.signature, &mut self.store, &request)
            .expect("publish child delivery");
        let committed = self.store.read_publication(self.profile).unwrap();
        assert_eq!(committed.frontier, u64::from(ordinal));
        assert_ne!(committed.head, current.head);
        assert_eq!(committed.transaction, request.transaction);
        assert_eq!(committed.pending.last().unwrap().effects, request.effects);
        assert_eq!(committed.pending[..current.pending.len()], current.pending);
        println!("published frontier={ordinal}");
    }
}

fn ceilings(machine: &mut Interp) {
    machine.set_slot_ceiling(SLOTS).unwrap();
    machine.set_chunk_ceiling(CHUNKS).unwrap();
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [mode, db, directory, rest @ ..] = &args[..] else {
        panic!("usage: ih_aot_child_restart MODE DB ATOM_DIR [WHOLE RAW]");
    };
    let mode = mode.to_str().unwrap();
    let directory = PathBuf::from(directory);
    let sources: Vec<Vec<u16>> = FIXTURE
        .iter()
        .map(|(_, _, source)| source.encode_utf16().collect())
        .collect();
    let mut remaining_bytes = MAX_ARTIFACT_BYTES;
    let wires: Vec<Vec<u8>> = FIXTURE
        .iter()
        .take(match mode {
            "second" => 1,
            "missing-catalog" => 0,
            _ => FIXTURE.len(),
        })
        .map(|(name, id, _)| {
            let wire = read_atom(&directory.join(format!("{name}.aot")), &mut remaining_bytes);
            assert_eq!(hex(&digest(&wire)), *id, "trusted mapped artifact identity");
            wire
        })
        .collect();
    let inputs: Vec<_> = wires
        .iter()
        .zip(&sources)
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
    let mut grants: Vec<_> = inputs
        .iter()
        .map(|input| ChildGrant {
            child: 1,
            artifact_id: input.binding.artifact_id,
        })
        .collect();
    if mode == "second" {
        grants.push(ChildGrant {
            child: 2,
            artifact_id: inputs[0].binding.artifact_id,
        });
    }
    if mode == "missing-grant" {
        grants.remove(0);
    }
    let mut budget = ColdVerificationBudget::default();
    let catalog = Rc::new(
        NativeChildCatalog::new_with_budget(&inputs, &grants, &mut budget)
            .expect("trusted child catalog"),
    );
    let root_wires: Vec<_> = ROOTS
        .iter()
        .map(|(name, _, _)| read_atom(&directory.join(format!("{name}.aot")), &mut remaining_bytes))
        .collect();
    let verified_roots: Vec<_> = ROOTS
        .iter()
        .zip(&root_wires)
        .map(|((name, _, _), wire)| {
            budget
                .verify_root_driver(wire)
                .unwrap_or_else(|err| panic!("verified root driver {name}: {err:?}"))
        })
        .collect();
    let roots = ROOTS
        .iter()
        .zip(&verified_roots)
        .map(|(&(name, pinned_id, source), verified)| {
            let artifact_id = *verified.artifact_id();
            assert_eq!(
                hex(&artifact_id),
                pinned_id,
                "trusted root artifact identity"
            );
            let source: Vec<u16> = source.encode_utf16().collect();
            let binding = SourceBinding {
                artifact_id,
                context: TRUSTED_SCRIPT_CONTEXT,
                entry: 0,
                source: &source,
            };
            let authorized = verified
                .authorize_root(&binding, &source)
                .expect("trusted root source");
            (name, authorized)
        })
        .collect();
    if matches!(
        mode,
        "resume" | "inspect" | "missing-grant" | "missing-catalog" | "refusals" | "authority"
    ) {
        assert!(Path::new(db).is_file(), "expected an existing publication");
    }
    let install = wires.get(1).map(|wire| {
        budget
            .verify_rooted_script(wire)
            .expect("verified install artifact")
    });
    let mut history = History::open(Path::new(db), catalog, roots);
    if mode == "second" {
        let mut session = history.fresh();
        let outcome = history.deliver(&mut session, "second", FUNDED).unwrap();
        check_outcome("second", &outcome, SECOND_EFFECTS);
        history.publish(&mut session, 1, "second", outcome, Vec::new());
        return;
    }
    let artifact = install.expect("verified install artifact");
    let mut session = match mode {
        "uninterrupted" | "publish" => {
            let mut session = history.fresh();
            let outcome = history.deliver(&mut session, "seed", FUNDED).unwrap();
            check_outcome("seed", &outcome, SEED_EFFECTS);
            let transaction = binding(session.machine(), &artifact);
            history.publish(&mut session, 1, "seed", outcome, transaction);
            if mode == "publish" {
                return;
            }
            session
        }
        "resume" => {
            let [whole, raw] = rest else {
                panic!("resume expects prior funded fuel and raw receipt")
            };
            let whole: u64 = whole.to_str().unwrap().parse().unwrap();
            let raw: u64 = raw.to_str().unwrap().parse().unwrap();
            let prior = history.store.read_publication(history.profile).unwrap();
            let mut short = history.resume(&artifact, 1);
            let refusal = history.deliver(&mut short, "invoke", whole - 1);
            assert!(
                matches!(
                    refusal,
                    Err(DeliveryError::Fuel { attempted_raw: Some(attempted_raw), attempted_whole: Some(attempted_whole), .. })
                        if attempted_raw == raw && attempted_whole == whole
                ),
                "{refusal:?}"
            );
            drop(short);
            assert_eq!(
                history.store.read_publication(history.profile).unwrap(),
                prior
            );
            println!("short delivery refused {refusal:?}");
            history.resume(&artifact, 1)
        }
        "inspect" => {
            let _ = history.resume(&artifact, 2);
            let committed = history.store.read_publication(history.profile).unwrap();
            let effects: Vec<_> = committed
                .pending
                .iter()
                .flat_map(|batch| &batch.effects)
                .map(|effect| (effect.tag, effect.bytes.as_slice()))
                .collect();
            assert_eq!(
                effects,
                SEED_EFFECTS
                    .iter()
                    .chain(INVOKE_EFFECTS)
                    .map(|bytes| (TAG, *bytes))
                    .collect::<Vec<_>>()
            );
            println!("inspected frontier=2 effects={effects:?}");
            return;
        }
        "refusals" | "authority" => {
            let mut session = history.resume(&artifact, 1);
            let outcome = history.deliver(&mut session, mode, FUNDED).unwrap();
            let effects = if mode == "refusals" {
                REFUSAL_EFFECTS
            } else {
                AUTHORITY_EFFECTS
            };
            check_outcome(mode, &outcome, effects);
            return;
        }
        "missing-grant" | "missing-catalog" => panic!("incompatible history was accepted"),
        _ => panic!("unknown mode"),
    };
    let exact = if mode == "resume" {
        Some(rest[0].to_str().unwrap().parse::<u64>().unwrap())
    } else {
        None
    };
    let outcome = history
        .deliver(&mut session, "invoke", exact.unwrap_or(FUNDED))
        .unwrap();
    if let Some(whole) = exact {
        assert_eq!(outcome.receipt.whole, whole);
        assert_eq!(outcome.receipt.remaining, 0);
    }
    check_outcome("invoke", &outcome, INVOKE_EFFECTS);
    assert_eq!(
        (
            outcome.receipt.raw,
            outcome.receipt.whole,
            outcome.dispatched
        ),
        (INVOKE_RAW, INVOKE_WHOLE, INVOKE_DISPATCHES)
    );
    let transaction = binding(session.machine(), &artifact);
    history.publish(&mut session, 2, "invoke", outcome, transaction);
}
