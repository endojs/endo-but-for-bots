//! Real process exits around the public adapter's SQLite group commit.

use super::{
    assert_matching_publications, assert_matching_store_state, bytes, Packet, ATTEMPT, FUEL,
    TRANSACTION,
};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits};
use ironhorse_snapshot::store::{MemoryStore, StoreError};
use ironhorse_store_sqlite::{set_publication_test_hook, SqliteHeapStore};
use std::path::Path;
use std::process::{self, Command};

const WORKER_CASE: &str = "writer_exit::authorized_child_writer_exit_worker";
const PHASE: &str = "IH_ADAPTER_WRITER_EXIT_PHASE";
const DATABASE: &str = "IH_ADAPTER_WRITER_EXIT_DATABASE";
const BASE_TOKEN: &str = "IH_ADAPTER_WRITER_EXIT_BASE_TOKEN";
const B_RAW: &str = "IH_ADAPTER_WRITER_EXIT_B_RAW";
const B_WHOLE: &str = "IH_ADAPTER_WRITER_EXIT_B_WHOLE";
const BEFORE: i32 = 81;
const AFTER: i32 = 82;
const RETRY_AFTER_ROLLBACK: [u8; 16] = [0x62; 16];
const CONTINUATION: [u8; 16] = [0x63; 16];
const CONTINUATION_TRANSACTION: &[u8] = b"continued child group:4";
const EXPECTED_GROUP: &[&[u8]] = &[&[2, 2, 0, 7, 1], &[1], &[11], &[13], &[2], &[14]];
const EXPECTED_CONTINUATION: &[&[u8]] = &[&[4, 4, 0, 7, 1], &[3], &[15], &[4], &[21]];

fn die_before(committed: bool) -> Result<(), StoreError> {
    if !committed {
        process::exit(BEFORE);
    }
    Ok(())
}

fn die_after(committed: bool) -> Result<(), StoreError> {
    if committed {
        process::exit(AFTER);
    }
    Ok(())
}

fn stage_exact(machine: &mut DeliveryMachine<SqliteHeapStore>, raw: u64, whole: u64) {
    let before = machine.committed().unwrap();
    assert_eq!(before.frontier, 0);
    let a = machine.deliver(1, "point", FUEL).unwrap();
    assert!(matches!(
        machine.deliver(2, "fulfill", whole - 1),
        Err(Error::Fuel {
            attempted_raw: Some(attempted_raw),
            attempted_whole: Some(attempted_whole),
            last_settled_raw,
            ..
        }) if attempted_raw == raw
            && attempted_whole == whole
            && last_settled_raw > 0
            && last_settled_raw < raw
    ));
    let prefix = machine.usage();
    assert_eq!((prefix.inputs, prefix.output_records), (1, 1));
    assert_eq!(prefix.recovery_attempts, 1);
    assert_eq!(prefix.replay_executions, 1);
    assert_eq!(prefix.replay_raw, u128::from(a.raw));
    assert_eq!(machine.committed().unwrap(), before);
    let b = machine.deliver(2, "fulfill", whole).unwrap();
    assert_eq!((b.raw, b.whole, b.remaining), (raw, whole, 0));
    assert_eq!(machine.usage().output_records, EXPECTED_GROUP.len());
    assert_eq!(machine.committed().unwrap(), before);
}

#[test]
#[ignore = "launched in independent processes by the writer-exit qualification"]
fn authorized_child_writer_exit_worker() {
    let Ok(phase) = std::env::var(PHASE) else {
        return;
    };
    let database = std::env::var_os(DATABASE).unwrap();
    let base_token = std::env::var(BASE_TOKEN).unwrap();
    let raw = std::env::var(B_RAW).unwrap().parse().unwrap();
    let whole = std::env::var(B_WHOLE).unwrap().parse().unwrap();
    let packet = Packet::frozen();
    let limits = Limits::default();
    let program = packet.program();
    let store = SqliteHeapStore::open_allocator_collection_publication(
        database,
        program.profile_for(limits),
    )
    .unwrap();
    let mut machine = DeliveryMachine::resume_indexed(store, program, limits).unwrap();
    let state = machine.committed().unwrap();

    match phase.as_str() {
        "write-before" | "write-after" => {
            assert_eq!(hex::encode(&state.head.heap.0), base_token);
            stage_exact(&mut machine, raw, whole);
            println!("writer {phase}: staged A and exact B with durable frontier 0");
            set_publication_test_hook(if phase == "write-before" {
                die_before
            } else {
                die_after
            });
            machine.publish(ATTEMPT, TRANSACTION).unwrap();
            panic!("writer reached return from interrupted publication");
        }
        "recover-before" => {
            assert_eq!(state.frontier, 0);
            assert_eq!(hex::encode(&state.head.heap.0), base_token);
            assert_eq!(state.head.revision, 0);
            assert_eq!(state.transaction, b"seed");
            assert!(state.pending.is_empty());
            println!("recovery before commit: recovered the original frontier and empty outbox");
            stage_exact(&mut machine, raw, whole);
            machine.publish(RETRY_AFTER_ROLLBACK, TRANSACTION).unwrap();
        }
        "recover-after" => {
            assert_eq!(state.frontier, 2);
            assert_eq!(machine.usage().inputs, 0);
            assert_eq!(machine.usage().replay_executions, 0);
            println!("recovery after commit: recovered frontier 2 and skipped both inputs");
        }
        _ => panic!("unrecognized process phase {phase}"),
    }

    let recovered = machine.committed().unwrap();
    assert_eq!(recovered.frontier, 2);
    assert_eq!(recovered.transaction, TRANSACTION);
    assert_eq!(recovered.pending.len(), 1);
    let batch = &recovered.pending[0];
    let expected_attempt = if phase == "recover-before" {
        RETRY_AFTER_ROLLBACK
    } else {
        ATTEMPT
    };
    assert_eq!(batch.proof.id, expected_attempt);
    assert_eq!(hex::encode(&batch.proof.expected.heap.0), base_token);
    assert_eq!(batch.proof.committed, recovered.head);
    assert_eq!(bytes(batch), EXPECTED_GROUP);
    for ordinal in 0..EXPECTED_GROUP.len() {
        assert_eq!(
            batch.occurrence_id(ordinal),
            Some((recovered.head.heap, ordinal)),
        );
    }
    let point = machine.deliver(3, "point", FUEL).unwrap();
    let finish = machine.deliver(4, "finish", FUEL).unwrap();
    println!("continuation receipts {point:?} {finish:?}");
    machine
        .publish(CONTINUATION, CONTINUATION_TRANSACTION)
        .unwrap();
    let continued = machine.committed().unwrap();
    assert_eq!(continued.frontier, 4);
    assert_eq!(continued.pending.len(), 2);
    assert_eq!(continued.pending[0], *batch);
    assert_eq!(bytes(&continued.pending[1]), EXPECTED_CONTINUATION);
    machine.into_store().close().unwrap();
}

fn run_worker(phase: &str, path: &Path, base: &str, raw: u64, whole: u64, status: i32) -> String {
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", WORKER_CASE, "--nocapture"])
        .env(PHASE, phase)
        .env(DATABASE, path)
        .env(BASE_TOKEN, base)
        .env(B_RAW, raw.to_string())
        .env(B_WHOLE, whole.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    println!(
        "{phase} exited {:?}\n{stdout}{stderr}",
        result.status.code()
    );
    assert_eq!(result.status.code(), Some(status));
    assert!(stdout.contains("running 1 test"));
    if status == 0 {
        assert!(stdout.contains("recovery "));
    } else {
        assert!(stdout.contains("staged A and exact B"));
    }
    stdout.into_owned()
}

#[test]
fn authorized_child_writer_exit_before_and_after_atomic_commit() {
    let packet = Packet::frozen();
    let limits = Limits::default();
    let directory = tempfile::tempdir().unwrap();
    for (cut, exit_status, expected_attempt) in [
        ("before", BEFORE, RETRY_AFTER_ROLLBACK),
        ("after", AFTER, ATTEMPT),
    ] {
        let mut funded = DeliveryMachine::create_indexed(
            MemoryStore::new_allocator_collection_publication(),
            packet.program(),
            limits,
            b"seed",
        )
        .unwrap();
        funded.deliver(1, "point", FUEL).unwrap();
        let b = funded.deliver(2, "fulfill", FUEL).unwrap();
        funded.publish(expected_attempt, TRANSACTION).unwrap();
        let point = funded.deliver(3, "point", FUEL).unwrap();
        let finish = funded.deliver(4, "finish", FUEL).unwrap();
        let continuation_receipts = format!("continuation receipts {point:?} {finish:?}");
        funded
            .publish(CONTINUATION, CONTINUATION_TRANSACTION)
            .unwrap();
        let expected = funded.committed().unwrap();
        let funded_store = funded.into_store();

        let path = directory.path().join(format!("{cut}.sqlite"));
        let program = packet.program();
        let profile = program.profile_for(limits);
        let store =
            SqliteHeapStore::create_allocator_collection_publication(&path, profile).unwrap();
        let seeded = DeliveryMachine::create_indexed(store, program, limits, b"seed").unwrap();
        let base = hex::encode(&seeded.committed().unwrap().head.heap.0);
        seeded.into_store().close().unwrap();

        run_worker(
            &format!("write-{cut}"),
            &path,
            &base,
            b.raw,
            b.whole,
            exit_status,
        );
        // No parent open or WAL read takes place between the writer and
        // recovery processes. The recovery opens the crash result first.
        let recovery = run_worker(&format!("recover-{cut}"), &path, &base, b.raw, b.whole, 0);
        assert!(recovery.lines().any(|line| line == continuation_receipts));

        let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
        let recovered = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
        assert_matching_publications(&expected, &recovered.committed().unwrap());
        let store = recovered.into_store();
        assert_matching_store_state(&funded_store, &store);
        store.close().unwrap();
    }
}
