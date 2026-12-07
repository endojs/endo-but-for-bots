//! Verify the populated Map through the same public consumer on both backends.
use super::{
    assert_matching_publications, assert_matching_store_state, bytes, lose_committed_reply, Atom,
    Packet, CLOSURE, FUEL, LIVE,
};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits};
use ironhorse_snapshot::decode_slot;
use ironhorse_snapshot::publication::{PublicationId, Reconciliation};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::{
    set_publication_test_hook, trial_map::TrialReadCounts, SqliteHeapStore,
};
use ironhorse_vm::aot::TRUSTED_SCRIPT_CONTEXT;
use ironhorse_vm::sha256::{hex, Sha256};
use ironhorse_vm::trial_map::successor::Base;
use ironhorse_vm::{DeliveryReceipt, Payload, Slot};
use serde_json::Value;
use std::path::Path;
use std::time::Instant;

#[path = "scale/physical.rs"]
mod physical;
#[path = "scale/rejection.rs"]
mod rejection;

const FILLS: &str = include_str!(
    "../../../engine/targets/native/fixtures/native-aot-indexed-closure-objects/inputs.json"
);
const FILLS_PER_COMMIT: u64 = 8;
const ENTRIES_PER_FILL: u64 = 64;
const COLLECTION_FUEL: u64 = 5_200_000;
// The 1,024-entry controls transfer 3,437 slot records and four extents.
// Fulfillment touches one slot page and rejection touches two. Bound the
// cold restoration and publication work independently of Map population.
const COLD_SLOT_RECORD_LIMIT: u64 = 4096;
const COLD_SLOT_PAGE_LIMIT: u64 = 2;
const COLD_CHUNK_EXTENT_LIMIT: u64 = 4;

const GROUP_EFFECTS: &[&[u8]] = &[
    &[2, 2, 0, 7, 1, 0],
    &[17, 19, 31],
    &[19, 31],
    &[1],
    &[11],
    &[13],
    &[2],
    &[14],
];
const PROBE_EFFECTS: &[&[u8]] = &[
    &[3, 0, 7, 1, 1, 1, 11],
    &[17, 19, 31],
    &[19, 31],
    &[3],
    &[15],
    &[4],
    &[21],
];

fn checked_object_key_script(source: &str, expected: &str) -> Atom {
    let atom = Atom::compile(source, TRUSTED_SCRIPT_CONTEXT);
    assert_eq!(hex(&atom.id), expected, "object-key artifact identity");
    atom
}

fn scale_packet() -> Packet {
    let mut packet = Packet::frozen().with_weak_target();
    let base: Value = serde_json::from_str(CLOSURE).unwrap();
    let seed = base["closureSeed"]["source"]
        .as_str()
        .unwrap()
        .replace(
            "globalThis.kept = ",
            "globalThis.selectedKey = { marker: 71 };\nglobalThis.kept = ",
        )
        .replace("[[1,", "[[selectedKey,");
    let select_object_key = |source: &str| source.replace("kept.get(1)", "kept.get(selectedKey)");
    packet.seed = checked_object_key_script(
        &select_object_key(&seed),
        "83fe76389358b49a25a1ebb25991b6391890a580af3560e84aa0c189b10497d2",
    );

    let fills: Value = serde_json::from_str(FILLS).unwrap();
    let live: Value = serde_json::from_str(LIVE).unwrap();
    packet.entries.retain(|(name, _)| *name == "fulfill");
    packet.entries.extend([
        (
            "fillTail",
            Atom::frozen(&fills, "closureObjectFill62", TRUSTED_SCRIPT_CONTEXT),
        ),
        (
            "fillBatch",
            Atom::frozen(&fills, "closureObjectFill64", TRUSTED_SCRIPT_CONTEXT),
        ),
        (
            "register",
            checked_object_key_script(
                &select_object_key(live["closureLiveSeed"]["source"].as_str().unwrap()),
                "2bc8490c9d1db05410e3f3ee742ee396e7906e0d2ba60cff4313b99fb64c3e78",
            ),
        ),
        (
            "a",
            checked_object_key_script(
                &select_object_key(live["closureLiveA"]["source"].as_str().unwrap()).replace(
                    "selected === saved.incAlias ? 1 : 0]",
                    "selected === saved.incAlias ? 1 : 0, kept.has({ marker: 71 }) ? 1 : 0]",
                ),
                "6668990bb8945be4a616f34086dff029693c6b4b0736cf4f585ec6c4aee8cba4",
            ),
        ),
        (
            "probe",
            checked_object_key_script(
                &select_object_key(live["closureLiveProbe"]["source"].as_str().unwrap()),
                "a41d4a6ed4b1024b46f745dc23a3da4fc6fd8aa169cac230d969479c552e1e16",
            ),
        ),
    ]);
    packet
}

fn id(frontier: u64) -> PublicationId {
    let mut id = *b"IHMAPSCL\0\0\0\0\0\0\0\0";
    id[8..].copy_from_slice(&frontier.to_be_bytes());
    id
}

fn fill<S: HeapStore>(machine: &mut DeliveryMachine<S>, size: u64, label: &str) -> u64 {
    fill_after(machine, size, label, 0)
}

fn fill_after<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    size: u64,
    label: &str,
    initial: u64,
) -> u64 {
    let initial_state = machine.committed().unwrap();
    assert_eq!(initial_state.frontier, initial);
    assert!(initial_state.pending.is_empty());

    let started = Instant::now();
    let fills = size / ENTRIES_PER_FILL;
    assert_eq!(fills * ENTRIES_PER_FILL, size);
    let mut raw = 0u128;
    let mut max_recovery_reserve = 0;
    for input in 1..=fills {
        let ordinal = initial + input;
        let entry = if input == 1 { "fillTail" } else { "fillBatch" };
        let receipt = machine
            .deliver(ordinal, entry, FUEL)
            .unwrap_or_else(|error| panic!("{label} fill input {ordinal}: {error:?}"));
        raw += u128::from(receipt.raw);
        if input.is_multiple_of(FILLS_PER_COMMIT) || input == fills {
            let usage = machine.usage();
            assert_eq!(usage.output_records, 0);
            max_recovery_reserve = max_recovery_reserve.max(usage.recovery_reserve);
            machine
                .publish(id(ordinal), b"scale fill")
                .unwrap_or_else(|error| panic!("{label} fill publication {ordinal}: {error:?}"));
        }
        if input.is_multiple_of(1024) || input == fills {
            println!(
                "{label} fill input={input}/{fills} max_recovery_reserve={max_recovery_reserve} raw={raw} elapsed_ms={}",
                started.elapsed().as_millis(),
            );
        }
    }
    let frontier = initial + fills + 1;
    machine.deliver(frontier, "register", FUEL).unwrap();
    machine.publish(id(frontier), b"scale ready").unwrap();
    let state = machine.committed().unwrap();
    assert_eq!(state.frontier, frontier);
    assert_eq!(
        state.head.revision,
        initial_state.head.revision + fills.div_ceil(FILLS_PER_COMMIT) + 1,
    );
    assert!(state.pending.is_empty());
    frontier
}

struct Audit {
    selected: Option<u32>,
    values: Vec<u32>,
    digest: Sha256,
}

impl Audit {
    fn new(size: u64) -> Self {
        Self {
            selected: None,
            values: Vec::with_capacity(size.try_into().unwrap()),
            digest: Sha256::new(),
        }
    }

    fn record(&mut self, ordinal: u64, key: &[u8], id: Slot) {
        let Payload::Reference(value) = id.value else {
            panic!("Map value at {ordinal} is not a reference");
        };
        assert_eq!(ordinal, self.values.len() as u64);
        if ordinal == 0 {
            assert_eq!(key[0], 1, "the first Map key must be a guest object");
            let slot = u32::try_from(u64::from_be_bytes(key[1..].try_into().unwrap())).unwrap();
            assert_ne!(slot, value.0);
            self.selected = Some(slot);
        } else {
            assert_eq!(key[0], 0, "fill keys are numeric");
            assert_eq!(
                f64::from_be_bytes(key[1..].try_into().unwrap()),
                (ordinal + 1) as f64,
            );
        }
        self.values.push(value.0);
        self.digest.update(key);
        self.digest.update(&value.0.to_be_bytes());
    }

    fn finish(mut self, size: u64) -> [u8; 32] {
        assert_eq!(self.values.len() as u64, size);
        self.values.sort_unstable();
        assert!(self.values.windows(2).all(|pair| pair[0] != pair[1]));
        let digest = self.digest.finalize();
        println!(
            "audited live={size} distinct={size} selected_key={} digest={}",
            self.selected.unwrap(),
            hex(&digest),
        );
        digest
    }
}

fn audit_memory(store: &MemoryStore, size: u64) -> [u8; 32] {
    let (headers, _) = store.mutable_map_directory().unwrap();
    let [header] = headers.as_slice() else {
        panic!("expected one live indexed Map");
    };
    assert_eq!(u64::from(header.count), size);
    let base = Base {
        header: *header,
        epoch: store.manifest().unwrap().epoch,
    };
    let mut audit = Audit::new(size);
    for ordinal in 0..size {
        let row = store
            .mutable_map_at_or_after(base, ordinal)
            .unwrap()
            .unwrap();
        assert_eq!(row.order.ordinal, ordinal);
        audit.record(ordinal, &row.canonical_key, row.value);
    }
    assert!(store.mutable_map_at_or_after(base, size).unwrap().is_none());
    audit.finish(size)
}

fn audit_sqlite(path: &Path, size: u64) -> [u8; 32] {
    audit_sqlite_at(path, size, 0)
}

fn audit_sqlite_at(path: &Path, size: u64, offset: u64) -> [u8; 32] {
    // A read-only observer checks committed rows after the exclusive writer
    // closes. This exhaustive audit stays outside the delivery measurements.
    let connection =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let (namespace, generation, count): (u64, u64, u64) = connection
        .query_row(
            "SELECT namespace, generation, entry_count FROM mutable_map_header",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(count, size);
    let mut statement = connection
        .prepare(
            "SELECT ordinal, key, value_slot FROM mutable_map_row
             WHERE namespace = ?1 AND generation = ?2 ORDER BY ordinal",
        )
        .unwrap();
    let mut rows = statement.query([namespace, generation]).unwrap();
    let mut audit = Audit::new(size);
    while let Some(row) = rows.next().unwrap() {
        let key = row.get_ref(1).unwrap().as_blob().unwrap();
        let value = row.get_ref(2).unwrap().as_blob().unwrap();
        let ordinal: u64 = row.get(0).unwrap();
        audit.record(
            ordinal.checked_sub(offset).unwrap(),
            key,
            decode_slot(value).unwrap(),
        );
    }
    audit.finish(size)
}

fn publish_funded<S: HeapStore>(
    machine: &mut DeliveryMachine<S>,
    frontier: u64,
) -> [DeliveryReceipt; 2] {
    let a = machine.deliver(frontier + 1, "a", FUEL).unwrap();
    let b = machine.deliver(frontier + 2, "fulfill", FUEL).unwrap();
    machine.publish(id(frontier + 2), b"scale group").unwrap();
    [a, b]
}

fn compare_receipt(exact: DeliveryReceipt, funded: DeliveryReceipt) {
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (funded.raw, funded.whole, 0)
    );
}

struct ScaleCase {
    packet: Packet,
    prefix: &'static [&'static str],
    settlement: &'static str,
    prefix_effect_count: usize,
    group_effects: &'static [&'static [u8]],
    probe_effects: &'static [&'static [u8]],
}

fn fulfillment_case() -> ScaleCase {
    ScaleCase {
        packet: scale_packet(),
        prefix: &["a"],
        settlement: "fulfill",
        prefix_effect_count: 3,
        group_effects: GROUP_EFFECTS,
        probe_effects: PROBE_EFFECTS,
    }
}

fn run_scale(size: u64, case: ScaleCase) {
    let ScaleCase {
        packet,
        prefix,
        settlement,
        prefix_effect_count,
        group_effects,
        probe_effects,
    } = case;
    let limits = Limits::default();
    let profile = packet.program().profile();
    println!(
        "public scale profile={} live={size} max_inputs={} max_recovery_work={}",
        hex(&profile),
        limits.max_inputs,
        limits.max_recovery_work,
    );

    let mut memory = DeliveryMachine::create_indexed(
        MemoryStore::new_allocator_collection_publication(),
        packet.program(),
        limits,
        b"seed",
    )
    .unwrap();
    let base = fill(&mut memory, size, "memory");
    let store = memory.into_store();
    let live = audit_memory(&store, size);
    let mut memory = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    let group_frontier = base + prefix.len() as u64 + 1;
    let mut funded_prefix = Vec::with_capacity(prefix.len());
    for (ordinal, &entry) in (base + 1..group_frontier).zip(prefix) {
        funded_prefix.push(memory.deliver(ordinal, entry, FUEL).unwrap());
    }
    let funded = memory.deliver(group_frontier, settlement, FUEL).unwrap();
    memory.publish(id(group_frontier), b"scale group").unwrap();
    let memory_group = memory.committed().unwrap();
    let [batch] = memory_group.pending.as_slice() else {
        panic!("expected one combined batch at size {size}");
    };
    assert_eq!(bytes(batch), group_effects);
    let memory_store = memory.into_store();
    assert_eq!(audit_memory(&memory_store, size), live);

    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("public-map.sqlite");
    let store =
        SqliteHeapStore::create_allocator_collection_publication(&database, profile).unwrap();
    let mut sqlite =
        DeliveryMachine::create_indexed(store, packet.program(), limits, b"seed").unwrap();
    assert_eq!(fill(&mut sqlite, size, "sqlite"), base);
    sqlite.into_store().close().unwrap();
    assert_eq!(audit_sqlite(&database, size), live);
    println!(
        "sqlite closed seed bytes={}",
        database.metadata().unwrap().len()
    );

    let reopen = || {
        let store =
            SqliteHeapStore::open_allocator_collection_publication(&database, profile).unwrap();
        DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap()
    };
    let mut sqlite = reopen();
    let predecessor = sqlite.committed().unwrap();
    for ((ordinal, &entry), &receipt) in (base + 1..group_frontier).zip(prefix).zip(&funded_prefix)
    {
        assert_eq!(sqlite.deliver(ordinal, entry, FUEL).unwrap(), receipt);
    }
    assert_eq!(sqlite.usage().output_records, prefix_effect_count);
    let short = sqlite.deliver(group_frontier, settlement, funded.whole - 1);
    let Err(Error::Fuel {
        attempted_raw: Some(raw),
        attempted_whole: Some(whole),
        last_settled_raw: settled,
        ..
    }) = short
    else {
        panic!("expected late one-short refusal at size {size}: {short:?}");
    };
    assert_eq!((raw, whole), (funded.raw, funded.whole));
    assert!(settled > 0 && settled < raw);
    let replay = sqlite.usage();
    assert_eq!(replay.inputs, prefix.len() as u64);
    assert_eq!(replay.replay_executions, prefix.len() as u64);
    assert_eq!(replay.output_records, prefix_effect_count);
    assert_eq!(replay.recovery_attempts, 1);
    assert_eq!(
        replay.replay_raw,
        funded_prefix
            .iter()
            .map(|receipt| u128::from(receipt.raw))
            .sum::<u128>()
    );
    assert_eq!(sqlite.committed().unwrap(), predecessor);
    compare_receipt(
        sqlite.deliver(group_frontier, settlement, whole).unwrap(),
        funded,
    );
    assert_eq!(sqlite.committed().unwrap(), predecessor);

    set_publication_test_hook(lose_committed_reply);
    let publish = sqlite.publish(id(group_frontier), b"scale group");
    set_publication_test_hook(|_| Ok(()));
    assert!(matches!(publish, Err(Error::Unresolved)));
    assert_eq!(sqlite.reconcile(true).unwrap(), Reconciliation::Committed);
    assert_matching_publications(&memory_group, &sqlite.committed().unwrap());
    let sqlite_store = sqlite.into_store();
    assert_matching_store_state(&memory_store, &sqlite_store);
    sqlite_store.close().unwrap();
    assert_eq!(audit_sqlite(&database, size), live);
    println!(
        "public group live={size} frontier={group_frontier} prefix={funded_prefix:?} {settlement}={raw}/{whole} refused_after={settled} replay={} recovery_spent={}",
        replay.replay_raw, replay.recovery_spent,
    );

    let mut memory =
        DeliveryMachine::resume_indexed(memory_store, packet.program(), limits).unwrap();
    let mut sqlite = reopen();
    let collect = group_frontier + 1;
    let collection = memory.collect(collect, COLLECTION_FUEL).unwrap();
    assert_eq!(
        sqlite.collect(collect, COLLECTION_FUEL).unwrap(),
        collection
    );
    memory.publish(id(collect), b"scale collect").unwrap();
    sqlite.publish(id(collect), b"scale collect").unwrap();
    assert_eq!(sqlite.committed().unwrap().pending.len(), 1);
    let notify = collect + 1;
    let notification = memory.notify_finalizations(notify, FUEL).unwrap();
    assert_eq!(
        sqlite.notify_finalizations(notify, FUEL).unwrap(),
        notification
    );
    memory.publish(id(notify), b"scale notify").unwrap();
    sqlite.publish(id(notify), b"scale notify").unwrap();
    assert_eq!(
        bytes(&sqlite.committed().unwrap().pending[1]),
        [&[11, 7][..], &[111, 7]]
    );
    let repeat = notify + 1;
    let repeated = sqlite.notify_finalizations(repeat, FUEL).unwrap();
    assert_eq!(repeated, memory.notify_finalizations(repeat, FUEL).unwrap());
    assert_eq!((repeated.raw, repeated.whole), (0, 0));
    memory
        .publish(id(repeat), b"scale repeat notification")
        .unwrap();
    sqlite
        .publish(id(repeat), b"scale repeat notification")
        .unwrap();
    assert_eq!(sqlite.committed().unwrap().pending.len(), 2);

    sqlite.into_store().close().unwrap();
    let store = SqliteHeapStore::open_allocator_collection_publication(&database, profile).unwrap();
    let opened = store.trial_read_counts();
    assert_eq!(
        (
            opened.rows,
            opened.slot_records,
            opened.slot_pages,
            opened.chunk_extents
        ),
        (0, 0, 0, 0)
    );
    let mut sqlite = DeliveryMachine::resume_indexed(store, packet.program(), limits).unwrap();
    let probe = repeat + 1;
    let observed = sqlite.deliver(probe, "probe", FUEL).unwrap();
    assert_eq!(memory.deliver(probe, "probe", FUEL).unwrap(), observed);
    sqlite.publish(id(probe), b"scale probe").unwrap();
    memory.publish(id(probe), b"scale probe").unwrap();
    let durable = sqlite.committed().unwrap();
    assert_matching_publications(&memory.committed().unwrap(), &durable);
    assert_eq!(bytes(&durable.pending[2]), probe_effects);
    let sqlite = sqlite.into_store();
    let cold = sqlite.trial_read_counts();
    check_cold_reads(cold);
    let memory = memory.into_store();
    assert_matching_store_state(&memory, &sqlite);
    sqlite.close().unwrap();
    assert_eq!(audit_memory(&memory, size), live);
    assert_eq!(audit_sqlite(&database, size), live);
    println!(
        "sqlite cold key_reads={} rows={} slot_records={} slot_pages={} chunk_extents={}",
        cold.key_reads - opened.key_reads,
        cold.rows - opened.rows,
        cold.slot_records - opened.slot_records,
        cold.slot_pages - opened.slot_pages,
        cold.chunk_extents - opened.chunk_extents,
    );
    println!(
        "public suffix live={size} frontier={probe} collect={}/{} notify={}/{} probe={}/{}",
        collection.raw,
        collection.whole,
        notification.raw,
        notification.whole,
        observed.raw,
        observed.whole,
    );
}

fn check_cold_reads(cold: TrialReadCounts) {
    assert_eq!(cold.key_reads, 1);
    assert_eq!(cold.rows, 1);
    assert!(cold.slot_records <= COLD_SLOT_RECORD_LIMIT, "{cold:?}");
    assert!(
        cold.slot_projection_rows <= COLD_SLOT_RECORD_LIMIT,
        "{cold:?}"
    );
    assert!(cold.slot_pages <= COLD_SLOT_PAGE_LIMIT, "{cold:?}");
    assert!(cold.chunk_extents <= COLD_CHUNK_EXTENT_LIMIT, "{cold:?}");
}

#[test]
fn public_authorized_child_group_preserves_1024_live_values() {
    run_scale(1_024, fulfillment_case());
}

#[test]
#[ignore = "million-entry public consumer qualification"]
fn public_authorized_child_group_preserves_million_live_values() {
    run_scale(1_000_000, fulfillment_case());
}
