//! Exercise live rejection and throw recovery across real SQLite writer exits.

use super::{
    audit_memory, audit_sqlite, check_cold_reads, fill, id, rejection::rejection_case, ScaleCase,
    COLLECTION_FUEL, ENTRIES_PER_FILL, FILLS_PER_COMMIT,
};
use crate::{assert_matching_publications, assert_matching_store_state, bytes, FUEL};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits};
use ironhorse_snapshot::publication::{PublicationHead, PublicationId, PublicationSnapshot};
use ironhorse_snapshot::store::{CommitToken, HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::{set_publication_test_hook, SqliteHeapStore};
use ironhorse_vm::sha256::hex;
use ironhorse_vm::DeliveryReceipt;
use std::path::Path;
use std::process::{self, Command};
use std::time::Instant;

const WORKER: &str = "scale::writer::populated_writer_worker";
const PHASE: &str = "IH_POPULATED_WRITER_PHASE";
const DATABASE: &str = "IH_POPULATED_WRITER_DATABASE";
const SIZE: &str = "IH_POPULATED_WRITER_SIZE";
const SEED_HEAD: &str = "IH_POPULATED_WRITER_SEED_HEAD";
const SETTLEMENT_RAW: &str = "IH_POPULATED_WRITER_SETTLEMENT_RAW";
const SETTLEMENT_WHOLE: &str = "IH_POPULATED_WRITER_SETTLEMENT_WHOLE";
const BEFORE: i32 = 81;
const AFTER: i32 = 82;
const GROUP: &[u8] = b"populated writer group";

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

fn reopen(path: &Path, case: &ScaleCase) -> DeliveryMachine<SqliteHeapStore> {
    let program = case.packet.program();
    let limits = Limits::default();
    let store =
        SqliteHeapStore::open_allocator_collection_publication(path, program.profile_for(limits))
            .unwrap();
    DeliveryMachine::resume_indexed(store, program, limits).unwrap()
}

fn group_attempt(frontier: u64, retry: bool) -> PublicationId {
    let mut attempt = id(frontier);
    if retry {
        attempt[0] = b'R';
    }
    attempt
}

fn assert_group(
    state: &PublicationSnapshot,
    base: u64,
    predecessor: PublicationHead,
    attempt: PublicationId,
    case: &ScaleCase,
) {
    assert_eq!(state.frontier, base + case.prefix.len() as u64 + 1);
    assert_eq!(state.transaction, GROUP);
    assert_eq!(state.head.revision, predecessor.revision + 1);
    assert_ne!(state.head.heap, predecessor.heap);
    assert!(state.last_disposition.is_none());
    let [batch] = state.pending.as_slice() else {
        panic!("expected the complete original batch");
    };
    assert_eq!(batch.proof.id, attempt);
    assert_eq!(batch.proof.expected, predecessor);
    assert_eq!(batch.proof.committed, state.head);
    assert_eq!(state.last_proof, Some(batch.proof));
    assert_eq!(bytes(batch), case.group_effects);
    for index in 0..batch.effects.len() {
        assert_eq!(batch.occurrence_id(index), Some((state.head.heap, index)));
    }
}

fn stage_exact(
    machine: &mut DeliveryMachine<SqliteHeapStore>,
    case: &ScaleCase,
    raw: u64,
    whole: u64,
) {
    let durable = machine.committed().unwrap();
    let mut prefix_raw = 0u128;
    for (index, entry) in case.prefix.iter().enumerate() {
        let receipt = machine
            .deliver(durable.frontier + index as u64 + 1, entry, FUEL)
            .unwrap();
        prefix_raw += u128::from(receipt.raw);
    }
    let frontier = durable.frontier + case.prefix.len() as u64 + 1;
    assert!(matches!(
        machine.deliver(frontier, case.settlement, whole - 1),
        Err(Error::Fuel {
            attempted_raw: Some(attempted_raw),
            attempted_whole: Some(attempted_whole),
            last_settled_raw,
            ..
        }) if attempted_raw == raw && attempted_whole == whole
            && last_settled_raw > 0 && last_settled_raw < raw
    ));
    let replay = machine.usage();
    assert_eq!(replay.inputs, case.prefix.len() as u64);
    assert_eq!(replay.replay_executions, replay.inputs);
    assert_eq!(replay.replay_raw, prefix_raw);
    assert_eq!(replay.recovery_attempts, 1);
    assert_eq!(replay.output_records, case.prefix_effect_count);
    let receipt = machine.deliver(frontier, case.settlement, whole).unwrap();
    assert_eq!(
        (receipt.raw, receipt.whole, receipt.remaining),
        (raw, whole, 0)
    );
    assert_eq!(machine.usage().output_records, case.group_effects.len());
    assert_eq!(machine.committed().unwrap(), durable);
    println!(
        "staged frontier={frontier} prefix_raw={prefix_raw} reject={raw}/{whole} recovery_spent={}",
        replay.recovery_spent
    );
}

fn collect_and_notify<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    group: &PublicationSnapshot,
) -> [DeliveryReceipt; 3] {
    let collect = group.frontier + 1;
    let collection = machine.collect(collect, COLLECTION_FUEL).unwrap();
    machine.publish(id(collect), b"writer collect").unwrap();
    assert_eq!(machine.committed().unwrap().pending, group.pending);

    let notify = collect + 1;
    let notification = machine.notify_finalizations(notify, FUEL).unwrap();
    machine.publish(id(notify), b"writer notify").unwrap();
    let notified = machine.committed().unwrap();
    assert_eq!(notified.pending.len(), 2);
    assert_eq!(bytes(&notified.pending[1]), [&[11, 7][..], &[111, 7]]);
    let repeat = notify + 1;
    let repeated = machine.notify_finalizations(repeat, FUEL).unwrap();
    assert_eq!((repeated.raw, repeated.whole), (0, 0));
    machine
        .publish(id(repeat), b"writer repeated notification")
        .unwrap();
    assert_eq!(machine.committed().unwrap().pending, notified.pending);
    [collection, notification, repeated]
}

fn probe<S: HeapStore>(machine: &mut DeliveryMachine<S>, case: &ScaleCase) -> DeliveryReceipt {
    let before = machine.committed().unwrap();
    let ordinal = before.frontier + 1;
    let receipt = machine.deliver(ordinal, "probe", FUEL).unwrap();
    machine.publish(id(ordinal), b"writer probe").unwrap();
    let after = machine.committed().unwrap();
    assert_eq!(after.pending.len(), 3);
    assert_eq!(after.pending[..2], before.pending);
    assert_eq!(bytes(&after.pending[2]), case.probe_effects);
    receipt
}

#[test]
#[ignore = "launched in independent processes by the populated writer qualification"]
fn populated_writer_worker() {
    let Ok(phase) = std::env::var(PHASE) else {
        return;
    };
    let path = std::path::PathBuf::from(std::env::var_os(DATABASE).unwrap());
    let size: u64 = std::env::var(SIZE).unwrap().parse().unwrap();
    let fills = size / ENTRIES_PER_FILL;
    let base = fills + 1;
    let predecessor = PublicationHead {
        heap: CommitToken(
            hex::decode(std::env::var(SEED_HEAD).unwrap())
                .unwrap()
                .try_into()
                .unwrap(),
        ),
        revision: fills.div_ceil(FILLS_PER_COMMIT) + 1,
    };
    let raw = std::env::var(SETTLEMENT_RAW).unwrap().parse().unwrap();
    let whole = std::env::var(SETTLEMENT_WHOLE).unwrap().parse().unwrap();
    let case = rejection_case();
    let frontier = base + case.prefix.len() as u64 + 1;
    let attempt = group_attempt(frontier, phase == "recover-before");
    let mut machine = reopen(&path, &case);
    let state = machine.committed().unwrap();
    assert_eq!(
        state.profile,
        case.packet.program().profile_for(Limits::default())
    );

    if phase == "recover-after" {
        assert_group(&state, base, predecessor, attempt, &case);
        let usage = machine.usage();
        assert_eq!(
            (usage.inputs, usage.replay_executions, usage.output_records),
            (0, 0, 0)
        );
        println!("recovered committed frontier={}", state.frontier);
    } else {
        assert_eq!(state.head, predecessor);
        assert_eq!(state.frontier, base);
        assert_eq!(state.transaction, b"scale ready");
        assert!(state.pending.is_empty());
        assert!(state.last_disposition.is_none());
        let proof = state.last_proof.unwrap();
        assert_eq!(proof.id, id(base));
        assert_eq!(proof.committed, predecessor);
        if phase == "recover-before" {
            println!("recovered predecessor frontier={base}");
        }
        stage_exact(&mut machine, &case, raw, whole);
        match phase.as_str() {
            "write-before" => set_publication_test_hook(die_before),
            "write-after" => set_publication_test_hook(die_after),
            "recover-before" => (),
            _ => panic!("unknown writer phase {phase}"),
        }
        machine.publish(attempt, GROUP).unwrap();
        assert_eq!(phase, "recover-before", "writer returned from publication");
    }
    let recovered = machine.committed().unwrap();
    assert_group(&recovered, base, predecessor, attempt, &case);
    let receipts = collect_and_notify(&mut machine, &recovered);
    machine.into_store().close().unwrap();

    let mut machine = reopen(&path, &case);
    let point = probe(&mut machine, &case);
    assert_eq!(
        machine.committed().unwrap().pending[0],
        recovered.pending[0]
    );
    let store = machine.into_store();
    let reads = store.trial_read_counts();
    check_cold_reads(reads);
    println!("continuation receipts {receipts:?} point={point:?}");
    println!("cold reads {reads:?}");
    store.close().unwrap();
}

fn run_writer_exit(size: u64) {
    let started = Instant::now();
    let case = rejection_case();
    let limits = Limits::default();
    let program = case.packet.program();
    let profile = program.profile_for(limits);
    let mut funded = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        case.packet.program(),
        limits,
        b"seed",
    )
    .unwrap();
    let base = fill(&mut funded, size, "funded writer control");
    let funded_store = funded.into_store();
    let live = audit_memory(&funded_store, size);
    let mut funded =
        DeliveryMachine::resume_indexed(funded_store, case.packet.program(), limits).unwrap();
    let funded_predecessor = funded.committed().unwrap().head;
    for (index, entry) in case.prefix.iter().enumerate() {
        funded
            .deliver(base + index as u64 + 1, entry, FUEL)
            .unwrap();
    }
    let frontier = base + case.prefix.len() as u64 + 1;
    let settlement = funded.deliver(frontier, case.settlement, FUEL).unwrap();
    let attempt = group_attempt(frontier, false);
    funded.publish(attempt, GROUP).unwrap();
    let group = funded.committed().unwrap();
    assert_group(&group, base, funded_predecessor, attempt, &case);
    let receipts = collect_and_notify(&mut funded, &group);
    let point = probe(&mut funded, &case);
    let expected_receipts = format!("continuation receipts {receipts:?} point={point:?}");
    let expected = funded.committed().unwrap();
    let funded_store = funded.into_store();
    assert_eq!(audit_memory(&funded_store, size), live);

    // The SQLite writer independently prepares the same public-adapter history.
    let directory = tempfile::tempdir().unwrap();
    let seed = directory.path().join("seed.sqlite");
    let store = SqliteHeapStore::create_allocator_collection_publication(&seed, profile).unwrap();
    let mut seeded = DeliveryMachine::create_indexed(store, program, limits, b"seed").unwrap();
    assert_eq!(fill(&mut seeded, size, "sqlite writer control"), base);
    let predecessor = seeded.committed().unwrap().head;
    seeded.into_store().close().unwrap();
    assert_eq!(audit_sqlite(&seed, size), live);

    // An observer can leave an empty WAL, but the copied main file must
    // contain every committed preparation frame.
    match seed.with_extension("sqlite-wal").metadata() {
        Ok(metadata) => assert_eq!(metadata.len(), 0, "seed WAL still has frames"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => panic!("inspect seed WAL: {error}"),
    }

    for (cut, exit_status) in [("before", BEFORE), ("after", AFTER)] {
        let path = directory.path().join(format!("{cut}.sqlite"));
        std::fs::copy(&seed, &path).unwrap();
        // Each recovery process opens the crash result before the parent reads it.
        let run = |phase: &str, status: i32| {
            let result = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", WORKER, "--ignored", "--nocapture"])
                .env(PHASE, phase)
                .env(DATABASE, &path)
                .env(SIZE, size.to_string())
                .env(SEED_HEAD, hex::encode(predecessor.heap.0))
                .env(SETTLEMENT_RAW, settlement.raw.to_string())
                .env(SETTLEMENT_WHOLE, settlement.whole.to_string())
                .output()
                .unwrap();
            let stdout = String::from_utf8(result.stdout).unwrap();
            println!(
                "{phase} status={:?} {stdout}{}",
                result.status.code(),
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(result.status.code(), Some(status));
            assert!(stdout.contains("running 1 test"));
            stdout
        };
        assert!(run(&format!("write-{cut}"), exit_status).contains("staged frontier="));
        let recovered = run(&format!("recover-{cut}"), 0);
        assert!(recovered.lines().any(|line| line == expected_receipts));
        let machine = reopen(&path, &case);
        let state = machine.committed().unwrap();
        // The logical funded oracle is shared. The proven precommit abort
        // allocates a distinct publication identity for the replacement.
        let mut expected = expected.clone();
        expected.pending[0].proof.id = group_attempt(frontier, cut == "before");
        assert_eq!(state.pending[0].proof.expected, predecessor);
        assert_matching_publications(&expected, &state);
        let store = machine.into_store();
        assert_matching_store_state(&funded_store, &store);
        store.close().unwrap();
        assert_eq!(audit_sqlite(&path, size), live);
    }
    println!(
        "populated writer live={size} profile={} seed_bytes={} elapsed_ms={}",
        hex(&profile),
        seed.metadata().unwrap().len(),
        started.elapsed().as_millis()
    );
}

#[test]
fn public_authorized_child_writer_exit_preserves_1024_live_values() {
    run_writer_exit(1_024);
}

#[test]
#[ignore = "million-entry public consumer qualification"]
fn public_authorized_child_writer_exit_preserves_million_live_values() {
    run_writer_exit(1_000_000);
}
