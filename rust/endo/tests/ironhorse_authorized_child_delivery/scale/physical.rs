//! Check a real retired generation through the public Endo consumer.
use super::{
    assert_matching_publications, assert_matching_store_state, audit_sqlite_at, bytes,
    check_cold_reads, checked_object_key_script, fill_after, fulfillment_case, id,
    rejection::rejection_case, ScaleCase, COLLECTION_FUEL, FUEL,
};
use crate::explicit_root_throw::{profile_six_program, retry_exact, RefusalReceipt};
use endo::ironhorse_delivery::{DeliveryMachine, Limits};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::store::HeapStore;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::Instant;

const RETIRE: &str = include_str!(
    "../../../../engine/targets/native/fixtures/native-aot-indexed-closure-live-history/inputs.json"
);

#[derive(Debug, PartialEq, Eq)]
struct PhysicalRow {
    ordinal: u64,
    key: Vec<u8>,
    key_slot: Vec<u8>,
    value_slot: Vec<u8>,
}

fn physical_rows(path: &Path, generation: u64, first: u64, limit: u64) -> Vec<PhysicalRow> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT ordinal, key, key_slot, value_slot FROM mutable_map_row
         WHERE generation = ?1 AND ordinal >= ?2 ORDER BY ordinal LIMIT ?3",
        )
        .unwrap();
    statement
        .query_map([generation, first, limit], |row| {
            Ok(PhysicalRow {
                ordinal: row.get(0)?,
                key: row.get(1)?,
                key_slot: row.get(2)?,
                value_slot: row.get(3)?,
            })
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[derive(Debug, PartialEq, Eq)]
struct Refusals {
    terminal_throw: Option<RefusalReceipt>,
    settlement: RefusalReceipt,
}

fn retry(
    machine: &mut DeliveryMachine<SqliteHeapStore>,
    before: &PublicationSnapshot,
    case: &ScaleCase,
    terminal_throw: bool,
    funded_prefix: &[DeliveryReceipt],
    funded: DeliveryReceipt,
) -> Refusals {
    let base = before.frontier;
    let mut throw_refusal = None;
    for (index, (&entry, &receipt)) in case.prefix.iter().zip(funded_prefix).enumerate() {
        let ordinal = base + 1 + index as u64;
        if terminal_throw && entry == "throw" {
            let prefix_records = machine.usage().output_records;
            throw_refusal = Some(retry_exact(
                machine,
                before,
                ordinal,
                entry,
                receipt,
                prefix_records,
                &funded_prefix[..index],
            ));
        } else {
            assert_eq!(machine.deliver(ordinal, entry, FUEL).unwrap(), receipt);
        }
    }
    assert_eq!(throw_refusal.is_some(), terminal_throw);
    let group = base + case.prefix.len() as u64 + 1;
    let settlement = retry_exact(
        machine,
        before,
        group,
        case.settlement,
        funded,
        case.prefix_effect_count,
        funded_prefix,
    );
    assert_eq!(settlement.raw, funded.raw);
    machine.publish(id(group), b"scale group").unwrap();
    Refusals {
        terminal_throw: throw_refusal,
        settlement,
    }
}

fn cleanup(machine: &mut DeliveryMachine<SqliteHeapStore>, first: u64) -> [DeliveryReceipt; 3] {
    let collect = machine.collect(first, COLLECTION_FUEL).unwrap();
    machine.publish(id(first), b"scale collect").unwrap();
    assert_eq!(machine.committed().unwrap().pending.len(), 1);
    let notify = machine.notify_finalizations(first + 1, FUEL).unwrap();
    machine.publish(id(first + 1), b"scale notify").unwrap();
    let notified = machine.committed().unwrap();
    assert_eq!(notified.pending.len(), 2);
    assert_eq!(bytes(&notified.pending[1]), [&[11, 7][..], &[111, 7]]);
    let repeat = machine.notify_finalizations(first + 2, FUEL).unwrap();
    assert_eq!((repeat.raw, repeat.whole), (0, 0));
    machine
        .publish(id(first + 2), b"scale repeat notification")
        .unwrap();
    assert_eq!(machine.committed().unwrap().pending, notified.pending);
    [collect, notify, repeat]
}

fn run_pruning(size: u64, mut case: ScaleCase, terminal_throw: bool) {
    let start = Instant::now();
    if terminal_throw {
        case.packet.entries.retain(|(name, _)| *name != "throw");
    }
    let atom: Value = serde_json::from_str(RETIRE).unwrap();
    let retire = atom["closureLiveRetire"]["source"]
        .as_str()
        .unwrap()
        .replace("kept.get(1)", "kept.get(selectedKey)")
        .replace("kept.set(1,", "kept.set(selectedKey,");
    case.packet.entries.push((
        "retire",
        checked_object_key_script(
            &retire,
            "cb2d10658f8f07824c107b86b757afbd48f99eea7262d1bb89eda79c652bf922",
        ),
    ));
    let limits = Limits::default();
    let program = || {
        if terminal_throw {
            profile_six_program(&case.packet)
        } else {
            case.packet.program()
        }
    };
    let profile = program().profile_for(limits);
    let label = if terminal_throw {
        "terminal-throw"
    } else {
        case.settlement
    };
    let directory = tempfile::tempdir().unwrap();
    let prepared = directory.path().join("prepared.sqlite");
    let funded_path = directory.path().join("funded.sqlite");
    let deferred = directory.path().join("deferred.sqlite");
    let pruned = directory.path().join("pruned.sqlite");

    let store =
        SqliteHeapStore::create_allocator_collection_publication(&prepared, profile).unwrap();
    let mut machine = DeliveryMachine::create_indexed(store, program(), limits, b"seed").unwrap();
    // A real indexed clear retires the seed generation. Reinsert precisely
    // the same guest key/value references before filling the active generation.
    machine.deliver(1, "retire", FUEL).unwrap();
    machine.publish(id(1), b"retire seed generation").unwrap();
    let base = fill_after(&mut machine, size, label, 1);
    let group = base + case.prefix.len() as u64 + 1;
    let before = machine.committed().unwrap();
    let store = machine.into_store();
    let manifest = store.manifest().unwrap();
    let sections = store.small_section_hashes().unwrap();
    let directory_before = store.mutable_map_directory().unwrap();
    assert_eq!(directory_before.1.rows, size + 2);
    store.close().unwrap();

    let live = audit_sqlite_at(&prepared, size, 2);
    let retired = physical_rows(&prepared, 0, 0, 3);
    let current = physical_rows(&prepared, 1, 0, 2);
    assert_eq!(retired.len(), 2);
    assert_eq!(current.len(), 2);
    for (old, new) in retired.iter().zip(&current) {
        assert_eq!(new.ordinal, old.ordinal + 2);
        assert_eq!(
            (&new.key, &new.key_slot, &new.value_slot),
            (&old.key, &old.key_slot, &old.value_slot)
        );
    }

    // Closing the writer checkpoints the database. A subsequent read-only
    // observation can create an empty WAL, so check for frames, not a filename.
    let wal = prepared.with_extension("sqlite-wal");
    match wal.metadata() {
        Ok(metadata) => assert_eq!(metadata.len(), 0, "prepared WAL still has frames"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("inspect prepared WAL: {error}"),
    }
    let reopen = |path: &Path| {
        let store = SqliteHeapStore::open_allocator_collection_publication(path, profile).unwrap();
        DeliveryMachine::resume_indexed(store, program(), limits).unwrap()
    };
    fs::copy(&prepared, &funded_path).unwrap();
    let mut control = reopen(&funded_path);
    let funded_prefix: Vec<_> = (base + 1..group)
        .zip(case.prefix)
        .map(|(ordinal, entry)| control.deliver(ordinal, entry, FUEL).unwrap())
        .collect();
    assert_eq!(control.usage().output_records, case.prefix_effect_count);
    let funded = control.deliver(group, case.settlement, FUEL).unwrap();
    control.publish(id(group), b"scale group").unwrap();
    let reference = control.committed().unwrap();
    let [batch] = reference.pending.as_slice() else {
        panic!("expected one combined batch");
    };
    assert_eq!(bytes(batch), case.group_effects);
    control.into_store().close().unwrap();
    fs::remove_file(&funded_path).unwrap();

    fs::copy(&prepared, &deferred).unwrap();
    fs::copy(&prepared, &pruned).unwrap();
    fs::remove_file(&prepared).unwrap();
    for (call, expected) in [1, 1, 0].into_iter().enumerate() {
        let mut store =
            SqliteHeapStore::open_allocator_collection_publication(&pruned, profile).unwrap();
        assert_eq!(
            store
                .prune_retired_map_rows(profile, before.head, 1)
                .unwrap(),
            expected
        );
        assert_eq!(store.read_publication(profile).unwrap(), before);
        assert_eq!(store.manifest().unwrap(), manifest);
        assert_eq!(store.small_section_hashes().unwrap(), sections);
        assert_eq!(store.mutable_map_directory().unwrap(), directory_before);
        store.close().unwrap();
        assert_eq!(
            physical_rows(&pruned, 0, 0, 3),
            retired[(call + 1).min(2)..]
        );
        assert_eq!(physical_rows(&pruned, 1, 0, 2), current);
    }
    assert_eq!(audit_sqlite_at(&pruned, size, 2), live);
    assert_eq!(physical_rows(&deferred, 0, 0, 3), retired);
    assert_eq!(audit_sqlite_at(&deferred, size, 2), live);

    let mut deferred_machine = reopen(&deferred);
    let mut pruned_machine = reopen(&pruned);
    assert_eq!(deferred_machine.committed().unwrap(), before);
    assert_eq!(pruned_machine.committed().unwrap(), before);
    let refusal = retry(
        &mut deferred_machine,
        &before,
        &case,
        terminal_throw,
        &funded_prefix,
        funded,
    );
    assert_eq!(
        retry(
            &mut pruned_machine,
            &before,
            &case,
            terminal_throw,
            &funded_prefix,
            funded
        ),
        refusal
    );
    let deferred_group = deferred_machine.committed().unwrap();
    let pruned_group = pruned_machine.committed().unwrap();
    assert_matching_publications(&reference, &pruned_group);
    assert_matching_publications(&reference, &deferred_group);
    assert_eq!(
        deferred_group.last_proof.unwrap().transition_digest,
        pruned_group.last_proof.unwrap().transition_digest,
    );

    let cleanup_receipts = cleanup(&mut deferred_machine, group + 1);
    assert_eq!(cleanup(&mut pruned_machine, group + 1), cleanup_receipts);
    deferred_machine.into_store().close().unwrap();
    pruned_machine.into_store().close().unwrap();

    let probe = |path: &Path| {
        let store = SqliteHeapStore::open_allocator_collection_publication(path, profile).unwrap();
        let mut machine = DeliveryMachine::resume_indexed(store, program(), limits).unwrap();
        let receipt = machine.deliver(group + 4, "probe", FUEL).unwrap();
        machine.publish(id(group + 4), b"scale probe").unwrap();
        let snapshot = machine.committed().unwrap();
        assert_eq!(snapshot.frontier, group + 4);
        assert_eq!(bytes(&snapshot.pending[2]), case.probe_effects);
        let store = machine.into_store();
        let counts = store.trial_read_counts();
        check_cold_reads(counts);
        println!(
            "{label} cold live={size} path={} counts={counts:?}",
            path.display()
        );
        (receipt, snapshot, store)
    };
    let (left, deferred_head, deferred_store) = probe(&deferred);
    let (right, pruned_head, pruned_store) = probe(&pruned);
    assert_eq!(left, right);
    assert_matching_publications(&deferred_head, &pruned_head);
    assert_matching_store_state(&deferred_store, &pruned_store);
    deferred_store.close().unwrap();
    pruned_store.close().unwrap();
    assert_eq!(physical_rows(&deferred, 0, 0, 3), retired);
    assert!(physical_rows(&pruned, 0, 0, 3).is_empty());
    assert_eq!(audit_sqlite_at(&deferred, size, 2), live);
    assert_eq!(audit_sqlite_at(&pruned, size, 2), live);
    println!(
        "public physical {label} size={size} prepared={base} group={group} final={} removed=1+1+0 prefix={funded_prefix:?} refusal={refusal:?} cleanup={cleanup_receipts:?} probe={right:?} elapsed_ms={}",
        group + 4, start.elapsed().as_millis(),
    );
}

#[test]
fn public_pruning_preserves_populated_object_key_history() {
    run_pruning(1_024, fulfillment_case(), false);
}

#[test]
#[ignore = "million-entry public physical pruning qualification"]
fn public_pruning_preserves_million_object_key_history() {
    run_pruning(1_000_000, fulfillment_case(), false);
}

#[test]
fn public_pruning_preserves_populated_root_throw_rejection() {
    run_pruning(1_024, rejection_case(), false);
    run_pruning(1_024, rejection_case(), true);
}

#[test]
#[ignore = "million-entry public physical root throw and rejection qualification"]
fn public_pruning_preserves_million_root_throw_rejection() {
    run_pruning(1_000_000, rejection_case(), false);
    run_pruning(1_000_000, rejection_case(), true);
}
