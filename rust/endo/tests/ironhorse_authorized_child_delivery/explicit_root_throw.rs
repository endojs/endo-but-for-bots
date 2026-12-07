//! An explicit root throw through the authorized child public delivery adapter.

use super::{assert_matching_publications, assert_matching_store_state, bytes, Atom, Packet};
use super::{COMBINED, FUEL};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    combined_root_throw_source_digest, compiled_combined_metadata,
    compiled_combined_root_throw_metadata, Refusal, SourceBinding, COMBINED_ROOT_THROW_PROFILE,
    TRUSTED_SCRIPT_CONTEXT,
};
use ironhorse_vm::DeliveryReceipt;
use serde_json::Value;

const THROW_PREFIX: &str = r#"
    "use strict";
    globalThis.throwWrite = 73;
    Promise.resolve().then(() => {
        emit(new Uint8Array([31, globalThis.throwWrite]));
        Promise.resolve().then(() => emit(new Uint8Array([33, globalThis.throwWrite])));
    });
    Promise.resolve().then(() => emit(new Uint8Array([32, globalThis.throwWrite])));
"#;

// A mutates the selected child cell once. Both initial jobs read 73,
// with the nested job behind the second initial job. The throw itself has
// no output. The retained await then runs its catch and finally handlers.
const GROUP_EFFECTS: &[&[u8]] = &[
    &[2, 2, 0, 7, 1],
    &[31, 73],
    &[32, 73],
    &[33, 73],
    &[1],
    &[12],
    &[13],
    &[2],
    &[14],
];
// The retained reject branch finishes with 22. The next point mutation
// advances the selected cell to 4 and the root probe reads the saved 73.
const CONTINUATION_EFFECTS: &[&[u8]] = &[&[3], &[15], &[4], &[22], &[4, 4, 0, 7, 1], &[73]];

pub(super) fn successor_program() -> Program {
    program(true)
}

fn program(literal: bool) -> Program {
    let mut packet = Packet::frozen();
    let combined: Value = serde_json::from_str(COMBINED).unwrap();
    packet.entries.extend([
        (
            "reject",
            Atom::compile(
                combined["trusted"]["reject"].as_str().unwrap(),
                TRUSTED_SCRIPT_CONTEXT,
            ),
        ),
        (
            "readThrowWrite",
            Atom::compile(
                "emit(new Uint8Array([globalThis.throwWrite]));",
                TRUSTED_SCRIPT_CONTEXT,
            ),
        ),
    ]);
    if !literal {
        packet.entries.push((
            "throw",
            Atom::compile(
                &format!("{THROW_PREFIX}globalThis.throwMissingFunction();"),
                TRUSTED_SCRIPT_CONTEXT,
            ),
        ));
        return packet.program();
    }

    profile_six_program(&packet)
}

pub(super) fn profile_six_program(packet: &Packet) -> Program {
    // Compile offline, then verify and authorize exactly this UTF-16 source
    // under the packet's shared cold verification budget.
    let source: Vec<_> = format!("{THROW_PREFIX}throw 93;").encode_utf16().collect();
    let (code, symbols) =
        compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new()).unwrap();
    assert!(matches!(
        compiled_combined_metadata(&code, &symbols),
        Err(Refusal::Malformed)
    ));
    let metadata = compiled_combined_root_throw_metadata(&code, &symbols).unwrap();
    let wire = envelope(
        COMBINED_ROOT_THROW_PROFILE,
        combined_root_throw_source_digest(&source).unwrap(),
        &code,
        &symbols,
        &metadata,
    );
    packet.program_with_extra_entry(1, |budget| {
        let script = budget.verify_combined_root_throw_script(&wire).unwrap();
        let binding = SourceBinding {
            artifact_id: *script.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        };
        let entry = script
            .authorize_root(&binding, &source)
            .unwrap()
            .to_owned_entry();
        Some(("throw", entry))
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RefusalReceipt {
    pub(super) raw: u64,
    whole: u64,
    settled: u64,
    replay_raw: u128,
    recovery_spent: u128,
}

pub(super) fn retry_exact<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    predecessor: &PublicationSnapshot,
    ordinal: u64,
    name: &str,
    funded: DeliveryReceipt,
    prefix_records: usize,
    prefix_receipts: &[DeliveryReceipt],
) -> RefusalReceipt {
    let before = machine.usage();
    assert_eq!(before.inputs, ordinal - predecessor.frontier - 1);
    assert_eq!(before.output_records, prefix_records);
    let refused = machine
        .deliver(ordinal, name, funded.whole - 1)
        .unwrap_err();
    let Error::Fuel {
        attempted_raw: Some(raw),
        attempted_whole: Some(whole),
        last_settled_raw: settled,
        ..
    } = refused
    else {
        panic!("expected one-short {name} to refuse: {refused:?}");
    };
    assert_eq!(whole, funded.whole);
    assert!(0 < settled && settled < raw && raw <= funded.raw);
    assert_eq!(machine.committed().unwrap(), *predecessor);

    let replay = machine.usage();
    assert_eq!(replay.inputs, before.inputs);
    assert_eq!(replay.journal_bytes, before.journal_bytes);
    assert_eq!(replay.output_records, before.output_records);
    assert_eq!(replay.output_bytes, before.output_bytes);
    assert_eq!(
        replay.replay_executions,
        before.replay_executions + before.inputs
    );
    assert_eq!(replay.recovery_attempts, before.recovery_attempts + 1);
    assert_eq!(
        replay.replay_raw - before.replay_raw,
        prefix_receipts
            .iter()
            .map(|receipt| u128::from(receipt.raw))
            .sum::<u128>(),
    );
    let exact = machine.deliver(ordinal, name, funded.whole).unwrap();
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (funded.raw, funded.whole, 0),
    );
    assert_eq!(machine.committed().unwrap(), *predecessor);
    println!("{name} funded={funded:?} one-short={raw}/{whole} settled={settled} exact={exact:?}");
    RefusalReceipt {
        raw,
        whole,
        settled,
        replay_raw: replay.replay_raw - before.replay_raw,
        recovery_spent: replay.recovery_spent - before.recovery_spent,
    }
}

fn publish<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    predecessor: &PublicationSnapshot,
    frontier: u64,
    transaction: &[u8],
    effects: &[&[u8]],
) -> PublicationSnapshot {
    assert_eq!(machine.committed().unwrap(), *predecessor);
    let id = [u8::try_from(frontier).unwrap(); 16];
    machine.publish(id, transaction).unwrap();
    let current = machine.committed().unwrap();
    assert_eq!(current.frontier, frontier);
    assert_eq!(current.head.revision, predecessor.head.revision + 1);
    assert_eq!(current.transaction, transaction);
    let proof = current.last_proof.unwrap();
    assert_eq!(
        (proof.id, proof.expected, proof.committed),
        (id, predecessor.head, current.head)
    );
    let (batch, prefix) = current.pending.split_last().unwrap();
    assert_eq!(prefix, predecessor.pending);
    assert_eq!(batch.proof, proof);
    assert_eq!(bytes(batch), effects);
    for index in 0..effects.len() {
        assert_eq!(batch.occurrence_id(index), Some((current.head.heap, index)));
    }
    current
}

#[test]
fn explicit_root_throw_retries_and_replays_through_public_adapter() {
    let limits = Limits::default();
    let mut memory = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        successor_program(),
        limits,
        b"quiet seed",
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("explicit-root-throw.sqlite");
    let program = successor_program();
    let profile = program.profile_for(limits);
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let sqlite = DeliveryMachine::create_indexed(store, program, limits, b"quiet seed").unwrap();
    let sqlite_seed = sqlite.committed().unwrap();
    let memory_seed = memory.committed().unwrap();
    assert_matching_publications(&memory_seed, &sqlite_seed);
    sqlite.into_store().close().unwrap();

    let reopen = || {
        let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
        DeliveryMachine::resume_indexed(store, successor_program(), limits).unwrap()
    };
    let mut sqlite = reopen();
    let point = memory.deliver(1, "point", FUEL).unwrap();
    assert_eq!(sqlite.deliver(1, "point", FUEL).unwrap(), point);
    let throw = memory.deliver(2, "throw", FUEL).unwrap();
    assert_eq!(memory.usage().output_records, 4);
    retry_exact(&mut sqlite, &sqlite_seed, 2, "throw", throw, 1, &[point]);
    assert_eq!(sqlite.usage().output_records, 4);

    // Refusing reject also reconstructs the prior literal throw with its
    // original allowance and exact staged output.
    let reject = memory.deliver(3, "reject", FUEL).unwrap();
    retry_exact(
        &mut sqlite,
        &sqlite_seed,
        3,
        "reject",
        reject,
        4,
        &[point, throw],
    );
    let memory_group = publish(
        &mut memory,
        &memory_seed,
        3,
        b"throw and reject",
        GROUP_EFFECTS,
    );
    let sqlite_group = publish(
        &mut sqlite,
        &sqlite_seed,
        3,
        b"throw and reject",
        GROUP_EFFECTS,
    );
    assert_matching_publications(&memory_group, &sqlite_group);
    sqlite.into_store().close().unwrap();

    let mut sqlite = reopen();
    assert_eq!(sqlite.committed().unwrap(), sqlite_group);
    for (ordinal, name) in [(4, "finish"), (5, "point"), (6, "readThrowWrite")] {
        assert_eq!(
            sqlite.deliver(ordinal, name, FUEL).unwrap(),
            memory.deliver(ordinal, name, FUEL).unwrap(),
        );
    }
    let memory_final = publish(
        &mut memory,
        &memory_group,
        6,
        b"resume and probe",
        CONTINUATION_EFFECTS,
    );
    let sqlite_final = publish(
        &mut sqlite,
        &sqlite_group,
        6,
        b"resume and probe",
        CONTINUATION_EFFECTS,
    );
    assert_matching_publications(&memory_final, &sqlite_final);
    sqlite.into_store().close().unwrap();

    let sqlite = reopen();
    assert_eq!(sqlite.committed().unwrap(), sqlite_final);
    let sqlite = sqlite.into_store();
    assert_matching_store_state(&memory.into_store(), &sqlite);
    sqlite.close().unwrap();
}

#[test]
fn explicit_root_throw_profiles_refuse_cross_history_reopen() {
    assert_ne!(program(false).profile(), successor_program().profile());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("profile-crossing.sqlite");
    let limits = Limits::default();
    for literal in [false, true] {
        let admitted = program(literal);
        let profile = admitted.profile_for(limits);
        let store =
            SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
        let mut machine =
            DeliveryMachine::create_indexed(store, admitted, limits, b"quiet seed").unwrap();
        machine.deliver(1, "throw", FUEL).unwrap();
        let seed = machine.committed().unwrap();
        let predecessor = publish(
            &mut machine,
            &seed,
            1,
            b"profile-specific throw",
            &GROUP_EFFECTS[1..4],
        );
        machine.into_store().close().unwrap();
        let original_file = std::fs::read(&path).unwrap();

        let mismatched = program(!literal);
        let wrong_profile = mismatched.profile_for(limits);
        assert!(matches!(
            SqliteHeapStore::open_allocator_collection_publication(&path, wrong_profile),
            Err(StoreError::Snapshot(
                ironhorse_snapshot::SnapshotError::SignatureMismatch { .. }
            ))
        ));
        assert!(std::fs::read(&path).unwrap() == original_file);

        let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
        assert!(matches!(
            DeliveryMachine::resume_indexed(store, mismatched, limits),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication open mode",
            )))
        ));
        assert!(std::fs::read(&path).unwrap() == original_file);

        let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
        let machine = DeliveryMachine::resume_indexed(store, program(literal), limits).unwrap();
        assert_eq!(machine.committed().unwrap(), predecessor);
        assert_eq!(machine.usage().inputs, 0);
        machine.into_store().close().unwrap();
        std::fs::remove_file(&path).unwrap();
    }
}
