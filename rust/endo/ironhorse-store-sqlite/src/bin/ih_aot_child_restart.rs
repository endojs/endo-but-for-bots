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
        ChildCatalogArtifact, ChildGrant, NativeChildCatalog, SourceBinding, VerifiedRootedScript,
        MAPPED_SCRIPT_CONTEXT, MAX_ARTIFACT_BYTES,
    },
    parse_symbols_checked,
    sha256::{hex, Sha256},
    DeliveryCompletion, DeliveryControl, DeliveryError, DeliveryLimits, DeliveryOutcome, Interp,
    Kind, Payload, Slot, SlotIndex,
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
        "3d740631e2fcd93a587b6fc4f1f81a2867815fa5a411d36c425ca33c82be08ee",
        "61937276c65e23ec5ab9a626d1833c6580259b182fd1af28ab50c430f885e60c",
    ),
    (
        "seed",
        "eccf38ae1a1f84bd83936ff66ff0d0a56ce0cc60f1f0642be40a4f0149ed2a88",
        "0cfaae25b892e6e02e125f6dd3c6afe78521f1d1343303c3892a36f4067acd2d",
    ),
    (
        "invoke",
        "84c24c477edf6e72e7f1d7d3ac39e09348c118d397186c7a8176bf277836eb44",
        "da7413ab987524454a204bfb64060a3853453eb1779d7f441c681345caace77d",
    ),
    (
        "refusals",
        "ed298a2c5b446bccf0376445bc70f81431d705bc9f9d20a57002dabcc3a50c17",
        "008fe5673307d74d5ed17e4baf91cfd883663535e0c00c3951365daa5a522465",
    ),
    (
        "second",
        "eb7d4191e62786bd12d324aca13d857a95dd259a3a542e45aba7dc02319a8713",
        "7c582ee05e25c38834b4d79ce8efe5e1432af453bb1c8d070b93b46b316ba36c",
    ),
];

fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(bytes);
    hash.finalize()
}

fn read_atom(path: &Path) -> Vec<u8> {
    let file = fs::File::open(path).unwrap_or_else(|err| panic!("open {}: {err}", path.display()));
    assert!(file.metadata().unwrap().is_file());
    let mut bytes = Vec::new();
    file.take((MAX_ARTIFACT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(bytes.len() <= MAX_ARTIFACT_BYTES);
    bytes
}

fn trusted_root(
    session: &mut StoreSession,
    catalog: &Rc<NativeChildCatalog>,
    directory: &Path,
    name: &str,
    fuel: u64,
) -> Result<DeliveryOutcome, DeliveryError> {
    let (_, code_id, symbols_id) = ROOTS.iter().find(|root| root.0 == name).unwrap();
    let code = read_atom(&directory.join(format!("{name}.code")));
    let symbols = read_atom(&directory.join(format!("{name}.symbols")));
    assert_eq!(hex(&digest(&code)), *code_id, "trusted code");
    assert_eq!(hex(&digest(&symbols)), *symbols_id, "trusted symbols");
    session
        .machine()
        .validate_native_child_history(catalog)
        .unwrap();
    let names = parse_symbols_checked(&symbols).unwrap();
    let vm = session.machine_mut();
    let linked = vm.relink_native_delivery(&code, &names)?;
    vm.run_native_child_delivery_controlled(
        linked.into(),
        DeliveryLimits {
            fuel,
            max_output_records: 4,
            max_output_bytes: 64,
        },
        DeliveryControl::default(),
        catalog.clone(),
    )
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

struct History {
    store: SqliteHeapStore,
    profile: PublicationProfile,
    signature: Signature,
    catalog: Rc<NativeChildCatalog>,
    directory: PathBuf,
}

impl History {
    fn open(path: &Path, directory: PathBuf, catalog: Rc<NativeChildCatalog>) -> Self {
        let mut profile = Sha256::new();
        profile.update(b"IH-AOT-NATIVE-CHILD-SQLITE-1");
        profile.update(&Interp::boot_fingerprint());
        profile.update(&ironhorse_vm::cost_table::digest());
        profile.update(ironhorse_vm::MATH_PROVIDER.as_bytes());
        profile.update(&catalog.digest());
        profile.update(&TAG.to_be_bytes());
        profile.update(&SLOTS.to_be_bytes());
        profile.update(&(CHUNKS as u64).to_be_bytes());
        profile.update(&[4, 64]);
        for (name, code, symbols) in ROOTS {
            profile.update(name.as_bytes());
            profile.update(code.as_bytes());
            profile.update(symbols.as_bytes());
        }
        let profile = profile.finalize();
        let signature = Signature::new(format!("IH-AOT-NATIVE-CHILD-SQLITE-1/{}", hex(&profile)));
        let store = SqliteHeapStore::open_publication(path, profile).expect("open child history");
        Self {
            store,
            profile,
            signature,
            catalog,
            directory,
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
        trusted_root(session, &self.catalog, &self.directory, name, fuel)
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
        let (_, code, symbols) = ROOTS.iter().find(|root| root.0 == input).unwrap();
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
            input_digest: digest(&[&[ordinal][..], code.as_bytes(), symbols.as_bytes()].concat()),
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
    let wires: Vec<Vec<u8>> = FIXTURE
        .iter()
        .take(match mode {
            "second" => 1,
            "missing-catalog" => 0,
            _ => FIXTURE.len(),
        })
        .map(|(name, id, _)| {
            let wire = read_atom(&directory.join(format!("{name}.aot")));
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
    let catalog =
        Rc::new(NativeChildCatalog::new(&inputs, &grants).expect("trusted child catalog"));
    if matches!(
        mode,
        "resume" | "inspect" | "missing-grant" | "missing-catalog" | "refusals" | "authority"
    ) {
        assert!(Path::new(db).is_file(), "expected an existing publication");
    }
    let mut history = History::open(Path::new(db), directory, catalog);
    if mode == "second" {
        let mut session = history.fresh();
        let outcome = history.deliver(&mut session, "second", FUNDED).unwrap();
        check_outcome("second", &outcome, SECOND_EFFECTS);
        history.publish(&mut session, 1, "second", outcome, Vec::new());
        return;
    }
    let artifact = VerifiedRootedScript::verify(&wires[1]).expect("verified install artifact");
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
