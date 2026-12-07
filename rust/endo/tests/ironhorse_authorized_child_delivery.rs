#![cfg(all(feature = "native-delivery", feature = "publication-test-hooks"))]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::publication::{PendingBatch, PublicationSnapshot, Reconciliation};
use ironhorse_snapshot::store::{CommitToken, HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::{set_publication_test_hook, SqliteHeapStore};
use ironhorse_vm::aot::{
    combined_source_digest, compiled_combined_metadata, ChildCatalogArtifact, ChildGrant,
    ColdVerificationBudget, NativeChildCatalog, OwnedAuthorizedCombinedScript, SourceBinding,
    VerifiedCombinedScript, COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
};
use serde_json::Value;

#[path = "ironhorse_authorized_child_delivery/admission.rs"]
mod admission;
#[path = "ironhorse_authorized_child_delivery/registered_weak.rs"]
mod registered_weak;
#[path = "ironhorse_authorized_child_delivery/explicit_root_throw.rs"]
mod explicit_root_throw;
#[path = "ironhorse_authorized_child_delivery/reject_throw.rs"]
mod reject_throw;
#[path = "ironhorse_authorized_child_delivery/scale.rs"]
mod scale;
#[path = "ironhorse_authorized_child_delivery/writer_exit.rs"]
mod writer_exit;

const COMBINED: &str =
    include_str!("../../engine/targets/native/fixtures/native-aot-trial/combined-inputs.json");
const CLOSURE: &str =
    include_str!("../../engine/targets/native/fixtures/native-aot-indexed-closure/inputs.json");
const LIVE: &str = include_str!(
    "../../engine/targets/native/fixtures/native-aot-indexed-closure-live/inputs.json"
);
const PRUNING: &str = include_str!(
    "../../engine/targets/native/fixtures/native-aot-indexed-closure-pruning/inputs.json"
);
const FUEL: u64 = 1_000_000;
const TAG: u32 = 7;
const ATTEMPT: [u8; 16] = [0x41; 16];
const TRANSACTION: &[u8] = b"child group:2";

struct Atom {
    source: Vec<u16>,
    wire: Vec<u8>,
    id: [u8; 32],
    context: u16,
}

impl Atom {
    // Offline fixture producer. The delivery adapter receives only the
    // verified startup, catalog and named entry capabilities.
    fn compile(source: &str, context: u16) -> Self {
        let source: Vec<_> = source.encode_utf16().collect();
        let (code, symbols) =
            compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new()).unwrap();
        let metadata = compiled_combined_metadata(&code, &symbols).unwrap();
        let wire = envelope(
            COMBINED_PROFILE,
            combined_source_digest(context, &source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let id = *VerifiedCombinedScript::verify(&wire).unwrap().artifact_id();
        Self {
            source,
            wire,
            id,
            context,
        }
    }

    fn frozen(inputs: &Value, name: &str, context: u16) -> Self {
        let atom = Self::compile(inputs[name]["source"].as_str().unwrap(), context);
        assert_eq!(
            ironhorse_vm::sha256::hex(&atom.id),
            inputs[name]["artifact_sha256"].as_str().unwrap(),
            "{name}",
        );
        atom
    }

    fn binding(&self) -> SourceBinding<'_> {
        SourceBinding {
            artifact_id: self.id,
            context: self.context,
            entry: 0,
            source: &self.source,
        }
    }

    fn authorize(&self, budget: &mut ColdVerificationBudget) -> OwnedAuthorizedCombinedScript {
        budget
            .verify_combined_script(&self.wire)
            .unwrap()
            .authorize_root(&self.binding(), &self.source)
            .unwrap()
            .to_owned_entry()
    }
}

struct Packet {
    mapped: Vec<Atom>,
    seed: Atom,
    entries: Vec<(&'static str, Atom)>,
}

impl Packet {
    fn frozen() -> Self {
        let combined: Value = serde_json::from_str(COMBINED).unwrap();
        let closure: Value = serde_json::from_str(CLOSURE).unwrap();
        let mapped = ["child", "homeProbe"]
            .into_iter()
            .map(|name| {
                Atom::compile(
                    combined["mapped"][name].as_str().unwrap(),
                    MAPPED_SCRIPT_CONTEXT,
                )
            })
            .collect();
        let trusted = |name: &str| {
            Atom::compile(
                combined["trusted"][name].as_str().unwrap(),
                TRUSTED_SCRIPT_CONTEXT,
            )
        };
        Self {
            mapped,
            seed: Atom::frozen(&closure, "closureSeed", TRUSTED_SCRIPT_CONTEXT),
            entries: vec![
                (
                    "point",
                    Atom::frozen(&closure, "closureObserve", TRUSTED_SCRIPT_CONTEXT),
                ),
                ("fulfill", trusted("fulfill")),
                ("finish", trusted("finish")),
            ],
        }
    }

    fn with_weak_target(mut self) -> Self {
        let live: Value = serde_json::from_str(LIVE).unwrap();
        let pruning: Value = serde_json::from_str(PRUNING).unwrap();
        self.mapped.push(Atom::frozen(
            &pruning,
            "closurePruneWeak",
            MAPPED_SCRIPT_CONTEXT,
        ));
        self.entries.extend([
            (
                "register",
                Atom::frozen(&live, "closureLiveSeed", TRUSTED_SCRIPT_CONTEXT),
            ),
            (
                "probeWeak",
                Atom::frozen(&pruning, "closurePruneReobserve", TRUSTED_SCRIPT_CONTEXT),
            ),
        ]);
        self
    }

    fn program(&self) -> Program {
        self.program_with_home_probe_grant(1)
    }

    fn program_with_home_probe_grant(&self, home_probe_child: u32) -> Program {
        self.program_with_extra_entry(home_probe_child, |_| None)
    }

    fn program_with_extra_entry(
        &self,
        home_probe_child: u32,
        extra: impl FnOnce(
            &mut ColdVerificationBudget,
        ) -> Option<(&'static str, OwnedAuthorizedCombinedScript)>,
    ) -> Program {
        let mut budget = ColdVerificationBudget::default();
        let mapped: Vec<_> = self
            .mapped
            .iter()
            .map(|atom| ChildCatalogArtifact {
                wire: &atom.wire,
                binding: atom.binding(),
            })
            .collect();
        let grants: Vec<_> = self
            .mapped
            .iter()
            .enumerate()
            .map(|(index, atom)| ChildGrant {
                child: if index == 1 { home_probe_child } else { 1 },
                artifact_id: atom.id,
            })
            .collect();
        let catalog =
            NativeChildCatalog::new_combined_with_budget(&mapped, &grants, &mut budget).unwrap();
        let seed = self.seed.authorize(&mut budget);
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .map(|(name, atom)| (*name, atom.authorize(&mut budget)))
            .collect();
        entries.extend(extra(&mut budget));
        Program::authorized_child_allocator_collection(entries, TAG, catalog, seed)
            .expect("admit a verified shared-child program through the public adapter")
    }
}

fn bytes(batch: &PendingBatch) -> Vec<&[u8]> {
    batch
        .effects
        .iter()
        .map(|effect| {
            assert_eq!(effect.tag, TAG);
            effect.bytes.as_slice()
        })
        .collect()
}

fn assert_matching_publications(memory: &PublicationSnapshot, sqlite: &PublicationSnapshot) {
    assert_eq!(memory.profile, sqlite.profile);
    assert_eq!(memory.frontier, sqlite.frontier);
    assert_eq!(memory.head.revision, sqlite.head.revision);
    assert_eq!(memory.transaction, sqlite.transaction);
    assert_eq!(memory.pending.len(), sqlite.pending.len());
    for (memory, sqlite) in memory.pending.iter().zip(&sqlite.pending) {
        assert_eq!(memory.proof.id, sqlite.proof.id);
        assert_eq!(
            memory.proof.expected.revision,
            sqlite.proof.expected.revision
        );
        assert_eq!(
            memory.proof.committed.revision,
            sqlite.proof.committed.revision
        );
        assert_eq!(bytes(memory), bytes(sqlite));
        for index in 0..memory.effects.len() {
            assert_eq!(
                memory.occurrence_id(index),
                Some((memory.proof.committed.heap, index)),
            );
            assert_eq!(
                sqlite.occurrence_id(index),
                Some((sqlite.proof.committed.heap, index)),
            );
        }
    }
}

fn assert_matching_store_state(memory: &impl HeapStore, sqlite: &impl HeapStore) {
    // Commit tokens belong to independent histories. Compare allocator and
    // checkpoint metadata, Map directory and small-state section hashes.
    let mut memory_manifest = memory.manifest().unwrap();
    let mut sqlite_manifest = sqlite.manifest().unwrap();
    memory_manifest.token = CommitToken::ZERO;
    sqlite_manifest.token = CommitToken::ZERO;
    assert_eq!(memory_manifest, sqlite_manifest);
    assert_eq!(
        memory.mutable_map_directory().unwrap(),
        sqlite.mutable_map_directory().unwrap(),
    );
    assert_eq!(
        memory.small_section_hashes().unwrap(),
        sqlite.small_section_hashes().unwrap(),
    );
}

fn lose_committed_reply(committed: bool) -> Result<(), StoreError> {
    if committed {
        Err(StoreError::Io("lost committed child group reply".into()))
    } else {
        Ok(())
    }
}

#[test]
fn authorized_child_group_retries_and_reconciles_through_the_public_adapter() {
    let packet = Packet::frozen();
    let limits = Limits::default();
    let expected: &[&[u8]] = &[&[2, 2, 0, 7, 1], &[1], &[11], &[13], &[2], &[14]];
    let mut funded = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        packet.program(),
        limits,
        b"seed",
    )
    .unwrap();
    let funded_seed = funded.committed().unwrap();
    assert_eq!(funded_seed.frontier, 0);
    assert!(funded_seed.pending.is_empty());
    let a = funded.deliver(1, "point", FUEL).unwrap();
    let b = funded.deliver(2, "fulfill", FUEL).unwrap();
    assert_eq!(funded.committed().unwrap(), funded_seed);
    funded.publish(ATTEMPT, TRANSACTION).unwrap();
    let funded_group = funded.committed().unwrap();
    let [funded_batch] = funded_group.pending.as_slice() else {
        panic!("the funded group must commit one ordered batch")
    };
    assert_eq!(bytes(funded_batch), expected);

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("child-group.sqlite");
    let program = packet.program();
    let profile = program.profile_for(limits);
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let mut machine = DeliveryMachine::create_indexed(store, program, limits, b"seed").unwrap();
    let predecessor = machine.committed().unwrap();
    assert_eq!(predecessor.frontier, 0);
    assert!(predecessor.pending.is_empty());
    assert_eq!(machine.deliver(1, "point", FUEL).unwrap(), a);
    let prefix = machine.usage();
    assert_eq!(
        (prefix.inputs, prefix.output_records, prefix.output_bytes),
        (1, 1, 5)
    );
    assert_eq!(machine.committed().unwrap(), predecessor);
    assert!(matches!(
        machine.deliver(2, "notInCatalog", FUEL),
        Err(Error::Rejected("unknown entry"))
    ));
    let after_unknown = machine.usage();
    assert_eq!(after_unknown.inputs, prefix.inputs);
    assert_eq!(after_unknown.journal_bytes, prefix.journal_bytes);
    assert_eq!(after_unknown.output_records, prefix.output_records);
    assert_eq!(after_unknown.recovery_attempts, 0);
    assert_eq!(machine.committed().unwrap(), predecessor);

    let refused = machine.deliver(2, "fulfill", b.whole - 1);
    let Err(Error::Fuel {
        attempted_raw: Some(raw),
        attempted_whole: Some(whole),
        last_settled_raw: settled,
        ..
    }) = refused
    else {
        panic!("expected one-short B to refuse after doing private work: {refused:?}");
    };
    assert_eq!((raw, whole), (b.raw, b.whole));
    assert!(settled > 0 && settled < raw);
    let after_refusal = machine.usage();
    assert_eq!(after_refusal.inputs, prefix.inputs);
    assert_eq!(after_refusal.output_records, prefix.output_records);
    assert_eq!(after_refusal.output_bytes, prefix.output_bytes);
    assert_eq!(after_refusal.journal_bytes, prefix.journal_bytes);
    assert_eq!(after_refusal.recovery_attempts, 1);
    assert_eq!(after_refusal.replay_executions, 1);
    assert_eq!(after_refusal.replay_raw, u128::from(a.raw));
    assert!(after_refusal.recovery_spent > 0);
    assert_eq!(machine.committed().unwrap(), predecessor);

    let exact = machine.deliver(2, "fulfill", b.whole).unwrap();
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (b.raw, b.whole, 0)
    );
    assert_eq!(machine.usage().inputs, 2);
    assert_eq!(machine.usage().output_records, expected.len());
    assert_eq!(machine.committed().unwrap(), predecessor);

    set_publication_test_hook(lose_committed_reply);
    let result = machine.publish(ATTEMPT, TRANSACTION);
    set_publication_test_hook(|_| Ok(()));
    assert!(matches!(result, Err(Error::Unresolved)), "{result:?}");
    assert!(matches!(machine.committed(), Err(Error::Unresolved)));
    assert!(matches!(
        machine.deliver(3, "finish", FUEL),
        Err(Error::Unresolved)
    ));
    assert!(matches!(machine.abort(), Err(Error::Unresolved)));
    assert_eq!(machine.reconcile(true).unwrap(), Reconciliation::Committed);

    let recovered = machine.committed().unwrap();
    assert_eq!(recovered.frontier, 2);
    assert_eq!(recovered.head.revision, predecessor.head.revision + 1);
    assert_eq!(recovered.transaction, TRANSACTION);
    let [recovered_batch] = recovered.pending.as_slice() else {
        panic!("the recovered group must expose one complete batch")
    };
    assert_eq!(recovered_batch.proof.id, ATTEMPT);
    assert_eq!(recovered_batch.proof.expected, predecessor.head);
    assert_eq!(recovered_batch.proof.committed, recovered.head);
    assert_matching_publications(&funded_group, &recovered);
    let occurrences: Vec<_> = (0..expected.len())
        .map(|index| recovered_batch.occurrence_id(index).unwrap())
        .collect();
    assert_eq!(
        occurrences,
        (0..expected.len())
            .map(|index| (recovered.head.heap, index))
            .collect::<Vec<_>>(),
    );
    machine.into_store().close().unwrap();

    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    let mut reopened = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    let durable = reopened.committed().unwrap();
    assert_eq!(durable, recovered);
    assert_eq!(reopened.usage().inputs, 0);
    assert_eq!(reopened.usage().replay_executions, 0);
    assert_eq!(
        (0..expected.len())
            .map(|index| durable.pending[0].occurrence_id(index).unwrap())
            .collect::<Vec<_>>(),
        occurrences,
    );

    // The same guest Map lookup increments the retained child cell from 3
    // to 4. The awaiting frame and result reaction then finish in FIFO order.
    let probe = reopened.deliver(3, "point", FUEL).unwrap();
    let finish = reopened.deliver(4, "finish", FUEL).unwrap();
    assert_eq!(probe, funded.deliver(3, "point", FUEL).unwrap());
    assert_eq!(finish, funded.deliver(4, "finish", FUEL).unwrap());
    assert_eq!(reopened.committed().unwrap(), recovered);
    reopened
        .publish([0x42; 16], b"child continuation:4")
        .unwrap();
    funded.publish([0x42; 16], b"child continuation:4").unwrap();
    let funded_continued = funded.committed().unwrap();
    let continued = reopened.committed().unwrap();
    assert_eq!(continued.frontier, 4);
    assert_eq!(continued.pending[0], recovered.pending[0]);
    let suffix: &[&[u8]] = &[&[4, 4, 0, 7, 1], &[3], &[15], &[4], &[21]];
    assert_eq!(continued.pending.len(), 2);
    assert_eq!(bytes(&continued.pending[1]), suffix);
    assert_matching_publications(&funded_continued, &continued);

    let funded_store = funded.into_store();
    let sqlite_store = reopened.into_store();
    assert_matching_store_state(&funded_store, &sqlite_store);
    sqlite_store.close().unwrap();
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    let mut reopened = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    let mut reopened_memory =
        DeliveryMachine::resume_indexed(funded_store, packet.program(), limits).unwrap();
    assert_eq!(reopened.committed().unwrap(), continued);
    assert_eq!(reopened_memory.committed().unwrap(), funded_continued);
    assert_eq!(
        reopened.deliver(5, "point", FUEL).unwrap(),
        reopened_memory.deliver(5, "point", FUEL).unwrap(),
    );
    reopened
        .publish([0x43; 16], b"point after reopen:5")
        .unwrap();
    reopened_memory
        .publish([0x43; 16], b"point after reopen:5")
        .unwrap();
    let sqlite_final = reopened.committed().unwrap();
    let memory_final = reopened_memory.committed().unwrap();
    assert_eq!(sqlite_final.frontier, 5);
    assert_eq!(sqlite_final.pending.len(), 3);
    assert_eq!(sqlite_final.pending[..2], continued.pending);
    assert_eq!(memory_final.pending[..2], funded_continued.pending);
    assert_eq!(bytes(&sqlite_final.pending[2]), [&[5, 5, 0, 7, 1][..]]);
    assert_matching_publications(&memory_final, &sqlite_final);
    let memory_store = reopened_memory.into_store();
    let sqlite_store = reopened.into_store();
    assert_matching_store_state(&memory_store, &sqlite_store);
    sqlite_store.close().unwrap();
    println!(
        "authorized child A={}/{} B={}/{} refusal_settled={} replay_raw={} probe={}/{} finish={}/{}",
        a.raw, a.whole, b.raw, b.whole, settled, after_refusal.replay_raw,
        probe.raw, probe.whole, finish.raw, finish.whole,
    );
}

#[test]
fn authorized_child_collection_leaves_cleanup_for_a_later_published_input() {
    let packet = Packet::frozen().with_weak_target();
    let limits = Limits::default();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("child-cleanup.sqlite");
    let program = packet.program();
    let profile = program.profile_for(limits);
    let open = || SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    let resume = || DeliveryMachine::resume_indexed(open(), packet.program(), limits).unwrap();
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let mut machine = DeliveryMachine::create_indexed(store, program, limits, b"seed").unwrap();
    assert_eq!(machine.committed().unwrap().frontier, 0);
    assert!(machine.committed().unwrap().pending.is_empty());

    machine.deliver(1, "register", FUEL).unwrap();
    assert_eq!(machine.usage().output_records, 0);
    machine.publish([0x51; 16], b"registered").unwrap();
    let registered = machine.committed().unwrap();
    assert_eq!(registered.frontier, 1);
    assert!(registered.pending.is_empty());

    let collection = machine.collect(2, FUEL).unwrap();
    assert!(collection.raw > 0);
    assert_eq!(machine.usage().output_records, 0);
    assert_eq!(machine.committed().unwrap(), registered);
    machine.publish([0x52; 16], b"collected").unwrap();
    let collected = machine.committed().unwrap();
    assert_eq!(collected.frontier, 2);
    assert!(collected.pending.is_empty());
    assert_eq!(collected.transaction, b"collected");
    let store = machine.into_store();
    let manifest = store.manifest().unwrap();
    let maps = store.mutable_map_directory().unwrap();
    assert_eq!(manifest.collections, 1);
    assert_eq!(maps.0.len(), 1);
    assert_eq!(maps.0[0].count, 2);
    store.close().unwrap();

    // Reauthorize the same artifacts against a different valid grant set.
    // This replacement catalog cannot read or advance the existing history.
    let wrong = packet.program_with_home_probe_grant(2);
    assert_ne!(wrong.profile_for(limits), profile);
    assert!(matches!(
        DeliveryMachine::resume_indexed(open(), wrong, limits),
        Err(Error::Store(StoreError::Unsupported(_)))
    ));
    let store = open();
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.mutable_map_directory().unwrap(), maps);
    assert_eq!(store.read_publication(profile).unwrap(), collected);
    store.close().unwrap();

    let mut reopened = resume();
    let notify = reopened.notify_finalizations(3, FUEL).unwrap();
    assert!(notify.raw > 0);
    assert_eq!(reopened.usage().output_records, 2);
    assert_eq!(reopened.committed().unwrap(), collected);
    reopened.publish([0x53; 16], b"notified").unwrap();
    let notified = reopened.committed().unwrap();
    assert_eq!(notified.frontier, 3);
    let [batch] = notified.pending.as_slice() else {
        panic!("notify must publish the eligible child callback and its job")
    };
    let cleanup: &[&[u8]] = &[&[11, 7], &[111, 7]];
    assert_eq!(bytes(batch), cleanup);
    reopened.into_store().close().unwrap();

    let mut reopened = resume();
    assert_eq!(reopened.committed().unwrap(), notified);
    let repeated = reopened.notify_finalizations(4, FUEL).unwrap();
    assert_eq!((repeated.raw, repeated.whole), (0, 0));
    assert_eq!(reopened.usage().output_records, 0);
    reopened.publish([0x54; 16], b"repeat").unwrap();
    let terminal = reopened.committed().unwrap();
    assert_eq!(terminal.frontier, 4);
    assert_eq!(terminal.pending, notified.pending);
    reopened.into_store().close().unwrap();

    let mut reopened = resume();
    assert_eq!(reopened.committed().unwrap(), terminal);
    reopened.deliver(5, "probeWeak", FUEL).unwrap();
    reopened.publish([0x55; 16], b"observed").unwrap();
    let observed = reopened.committed().unwrap();
    assert_eq!(observed.frontier, 5);
    assert_eq!(observed.pending.len(), 2);
    assert_eq!(observed.pending[0], notified.pending[0]);
    let probe: &[&[u8]] = &[
        &[2, 2, 0, 7, 1, 1, 1, 11],
        &[17, 19, 23],
        &[17, 19, 31],
        &[19, 31],
    ];
    assert_eq!(bytes(&observed.pending[1]), probe);
    reopened.into_store().close().unwrap();
    println!(
        "authorized child collect={}/{} notify={}/{} repeat={}/{}",
        collection.raw, collection.whole, notify.raw, notify.whole, repeated.raw, repeated.whole,
    );
}
