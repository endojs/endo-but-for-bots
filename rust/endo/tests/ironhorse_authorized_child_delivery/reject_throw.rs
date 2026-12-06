//! Public adapter witness for an uncaught throw and a rejected retained await.

use super::{
    assert_matching_publications, assert_matching_store_state, bytes, Atom, Packet, COMBINED, FUEL,
};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits};
use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    aot::{compiled_combined_metadata, Refusal, TRUSTED_SCRIPT_CONTEXT},
    DeliveryReceipt,
};
use serde_json::Value;

const THROW: &str = r#"
    "use strict";
    globalThis.throwWrite = 73;
    Promise.resolve().then(() => {
        emit(new Uint8Array([31, globalThis.throwWrite]));
        Promise.resolve().then(() => emit(new Uint8Array([33, globalThis.throwWrite])));
    });
    Promise.resolve().then(() => emit(new Uint8Array([32, globalThis.throwWrite])));
    globalThis.throwMissingFunction();
    emit(new Uint8Array([99]));
"#;
const READ_THROW_WRITE: &str = "emit(new Uint8Array([globalThis.throwWrite]));";

// A moves the selected child cell 1 -> 2. The throw's jobs all see 73,
// including the nested job after the already queued job. Calling the missing
// function raises an uncaught TypeError. Neither it nor the unreachable 99
// produces a record. The rejected await emits its catch/finally sequence.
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
const NOTIFY_EFFECTS: &[&[u8]] = &[&[11, 7], &[111, 7]];
// The saved reject branch finishes with 22. The point mutation sees the
// capture at 3, the selected weak reference still live, and the dead one
// cleared with cleanup 11. The original root write also survived reopen.
const CONTINUATION_EFFECTS: &[&[u8]] = &[
    &[3],
    &[15],
    &[4],
    &[22],
    &[4, 4, 0, 7, 1, 1, 1, 11],
    &[17, 19, 23],
    &[17, 19, 31],
    &[19, 31],
    &[73],
];

#[derive(Clone, Copy)]
enum Input {
    Named(&'static str),
    Collect,
    Notify,
}

struct Publication {
    transaction: &'static str,
    inputs: &'static [Input],
    effects: &'static [&'static [u8]],
}

use Input::{Collect, Named, Notify};

const HISTORY: &[Publication] = &[
    Publication {
        transaction: "register weak target",
        inputs: &[Named("register")],
        effects: &[],
    },
    Publication {
        transaction: "point, throw and reject",
        inputs: &[Named("point"), Named("throw"), Named("reject")],
        effects: GROUP_EFFECTS,
    },
    Publication {
        transaction: "collect",
        inputs: &[Collect],
        effects: &[],
    },
    Publication {
        transaction: "notify",
        inputs: &[Notify],
        effects: NOTIFY_EFFECTS,
    },
    Publication {
        transaction: "notify again",
        inputs: &[Notify],
        effects: &[],
    },
    Publication {
        transaction: "finish rejected await and probe",
        inputs: &[Named("finish"), Named("probeWeak"), Named("readThrowWrite")],
        effects: CONTINUATION_EFFECTS,
    },
];

fn packet() -> Packet {
    let mut packet = Packet::frozen().with_weak_target();
    let combined: Value = serde_json::from_str(COMBINED).unwrap();
    packet.entries.extend([
        ("throw", Atom::compile(THROW, TRUSTED_SCRIPT_CONTEXT)),
        (
            "reject",
            Atom::compile(
                combined["trusted"]["reject"].as_str().unwrap(),
                TRUSTED_SCRIPT_CONTEXT,
            ),
        ),
        (
            "readThrowWrite",
            Atom::compile(READ_THROW_WRITE, TRUSTED_SCRIPT_CONTEXT),
        ),
    ]);
    packet
}

fn stage<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    input: Input,
    ordinal: u64,
) -> DeliveryReceipt {
    match input {
        Named(name) => machine.deliver(ordinal, name, FUEL),
        Collect => machine.collect(ordinal, FUEL),
        Notify => machine.notify_finalizations(ordinal, FUEL),
    }
    .unwrap()
}

fn publish<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    predecessor: &PublicationSnapshot,
    phase: &Publication,
    ordinal: u64,
) -> PublicationSnapshot {
    assert_eq!(machine.committed().unwrap(), *predecessor);
    let marker = [u8::try_from(ordinal).unwrap(); 16];
    machine
        .publish(marker, phase.transaction.as_bytes())
        .unwrap();
    let state = machine.committed().unwrap();
    assert_eq!(state.frontier, ordinal);
    assert_eq!(state.head.revision, predecessor.head.revision + 1);
    assert_eq!(state.transaction, phase.transaction.as_bytes());
    assert_eq!(
        &state.pending[..predecessor.pending.len()],
        &predecessor.pending,
    );
    let proof = state.last_proof.unwrap();
    assert_eq!(
        (proof.id, proof.expected, proof.committed),
        (marker, predecessor.head, state.head)
    );
    let next = &state.pending[predecessor.pending.len()..];
    if phase.effects.is_empty() {
        assert!(next.is_empty());
    } else {
        let [batch] = next else {
            panic!("expected one combined batch for {}", phase.transaction);
        };
        assert_eq!(batch.proof, proof);
        assert_eq!(bytes(batch), phase.effects);
        for index in 0..phase.effects.len() {
            assert_eq!(batch.occurrence_id(index), Some((state.head.heap, index)));
        }
    }
    state
}

#[test]
fn authorized_child_reject_throw_jobs_and_cleanup_survive_reopen() {
    let packet = packet();
    let limits = Limits::default();
    let mut memory = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        packet.program(),
        limits,
        b"quiet seed",
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("reject-throw.sqlite");
    let program = packet.program();
    let profile = program.profile_for(limits);
    let store = SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
    let sqlite = DeliveryMachine::create_indexed(store, program, limits, b"quiet seed").unwrap();
    let mut sqlite_state = sqlite.committed().unwrap();
    let mut memory_state = memory.committed().unwrap();
    assert_matching_publications(&memory_state, &sqlite_state);
    sqlite.into_store().close().unwrap();

    for phase in HISTORY {
        // Each SQLite arm starts at the last durable boundary. The funded
        // MemoryStore arm retains its StoreSession throughout the history.
        let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
        let mut sqlite = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
        assert_eq!(sqlite.committed().unwrap(), sqlite_state);
        let mut ordinal = sqlite_state.frontier;
        let mut receipts = Vec::new();
        for &input in phase.inputs {
            ordinal += 1;
            let funded = stage(&mut memory, input, ordinal);
            if matches!(input, Named("reject")) {
                let before = sqlite.usage();
                assert_eq!((before.inputs, before.output_records), (2, 4));
                let refused = sqlite
                    .deliver(ordinal, "reject", funded.whole - 1)
                    .unwrap_err();
                let Error::Fuel {
                    attempted_raw: Some(raw),
                    attempted_whole: Some(whole),
                    last_settled_raw: settled,
                    ..
                } = refused
                else {
                    panic!("expected one-short rejected await to refuse: {refused:?}");
                };
                assert_eq!(whole, funded.whole);
                assert!(0 < settled && settled < raw && raw <= funded.raw);
                let replay = sqlite.usage();
                assert_eq!((replay.inputs, replay.output_records), (2, 4));
                assert_eq!(replay.replay_executions, 2);
                assert_eq!(replay.recovery_attempts, 1);
                assert_eq!(sqlite.committed().unwrap(), sqlite_state);
                let exact = sqlite.deliver(ordinal, "reject", funded.whole).unwrap();
                assert_eq!(
                    (exact.raw, exact.whole, exact.remaining),
                    (funded.raw, funded.whole, 0)
                );
                println!("reject one-short attempted={raw}/{whole} settled={settled}");
            } else {
                assert_eq!(stage(&mut sqlite, input, ordinal), funded);
            }
            receipts.push(funded);
        }
        if phase.transaction == "notify again" {
            assert_eq!((receipts[0].raw, receipts[0].whole), (0, 0));
        }
        memory_state = publish(&mut memory, &memory_state, phase, ordinal);
        sqlite_state = publish(&mut sqlite, &sqlite_state, phase, ordinal);
        assert_matching_publications(&memory_state, &sqlite_state);
        println!(
            "{} frontier={ordinal} receipts={receipts:?} effects={:?}",
            phase.transaction, phase.effects,
        );
        sqlite.into_store().close().unwrap();
    }

    assert_eq!(memory_state.frontier, 10);
    assert_eq!(memory_state.pending.len(), 3);
    let memory = memory.into_store();
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    let sqlite = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    assert_eq!(sqlite.committed().unwrap(), sqlite_state);
    let sqlite = sqlite.into_store();
    assert_matching_store_state(&memory, &sqlite);
    let manifest = sqlite.manifest().unwrap();
    assert_eq!((manifest.cranks, manifest.collections), (10, 1));
    assert_eq!(sqlite.mutable_map_directory().unwrap().0[0].count, 2);
    sqlite.close().unwrap();
}

#[test]
fn profile_five_refuses_an_explicit_uncaught_throw() {
    // Preserve the original failing source and isolate its final opcode.
    // The offline compiler lowers both Scripts, but the current combined
    // profile does not admit a general THROW in this context.
    let original = THROW.replace(
        "globalThis.throwMissingFunction();\n    emit(new Uint8Array([99]));",
        "throw 93;",
    );
    assert!(original.contains("throw 93;"));
    for source in ["throw 93;", original.as_str()] {
        let source: Vec<_> = source.encode_utf16().collect();
        let (code, symbols) =
            compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new()).unwrap();
        assert!(matches!(
            compiled_combined_metadata(&code, &symbols),
            Err(Refusal::Malformed)
        ));
    }
}
