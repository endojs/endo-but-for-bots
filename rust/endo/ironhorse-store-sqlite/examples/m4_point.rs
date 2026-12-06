//! Fresh-process scalar Map control. The probe accepts no oracle or sidecar.
#![forbid(unsafe_code)]

use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{catch_store_fault, resume_from_store_lazy};
use ironhorse_snapshot::{
    encode_slot, image_to_batch, validate_store_content, CommitToken, HeapStoreCommit,
    MachineSnapshot, Signature, SLOTS_PER_PAGE, SLOT_RECORD_BYTES,
};
use ironhorse_store_sqlite::trial_map::{trial_signature, TrialReadAccess};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{parse_symbols, Interp, Kind, Payload, Slot, SymbolName};
use std::cell::RefCell;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

fn limits(vm: &mut Interp) {
    vm.set_slot_ceiling(16_000_000).unwrap();
    vm.set_chunk_ceiling(512 * 1024 * 1024).unwrap();
}

fn signature() -> Signature {
    Signature::new("ironhorse-m4-fixture-v1")
}

fn script(source: &str) -> (Vec<u8>, Vec<SymbolName>) {
    let (code, names) = compile_atoms_goal(source, Goal::Script, true).unwrap();
    (code, parse_symbols(&names))
}

// Keep the external oracle out of guest bytecode, strings and dead arrays.
// JS constructs the complete ordinary reference graph. Before the initial
// commit replace *only* the placeholder Number payloads in the seed batch.
// A scalar substitution leaves the page-edge summaries unchanged. Revalidate
// the full stored image before accepting it for conversion.
fn seed(path: &Path, size: usize, sidecar: &Path) {
    assert!(!path.exists());
    let mut vm = Interp::new();
    limits(&mut vm);
    let (code, names) = script(&format!(
        "lockdown(); var m = new Map();
         for (let i = 0; i < {size}; ++i) m.set(1099511627776 + 4 * i, {{ marker: -0.5 }});"
    ));
    vm.link_intrinsics(&names);
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    let image = vm.snapshot_image(&signature()).unwrap();
    drop(vm);
    let mut batch = image_to_batch(&image, 1, CommitToken::ZERO);
    let mut maps = image
        .collections
        .iter()
        .filter(|m| m.kind == 0 && m.entries.len() == size);
    let map = maps.next().unwrap();
    assert!(maps.next().is_none());
    let mut input = io::stdin().lock();
    let mut slots = BufWriter::new(std::fs::File::create_new(sidecar).unwrap());
    let mut encoded = Vec::with_capacity(SLOT_RECORD_BYTES);
    for (key, value) in &map.entries {
        let mut row = [0; 12];
        input.read_exact(&mut row).unwrap();
        let expected = u64::from_le_bytes(row[..8].try_into().unwrap());
        let unsigned = u32::from_le_bytes(row[8..].try_into().unwrap());
        assert_eq!(key.as_number(), Some(expected as f64));
        assert_ne!(unsigned, 0);
        let Payload::Reference(owner) = value.value else {
            panic!("expected marker object")
        };
        let instance = image.slots[owner.0 as usize];
        assert_eq!(instance.kind, Kind::Instance);
        let property = instance.next.0;
        let mut marker = image.slots[property as usize];
        assert_eq!(marker.as_number(), Some(-0.5));
        assert_eq!(marker.next, ironhorse_vm::SlotIndex::NULL);
        marker.value = Slot::number(f64::from(unsigned)).value;
        let (page, bytes) = &mut batch.slot_pages[(property / SLOTS_PER_PAGE) as usize];
        assert_eq!(*page, property / SLOTS_PER_PAGE);
        let at = (property % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
        encoded.clear();
        encode_slot(&marker, &mut encoded);
        bytes[at..at + SLOT_RECORD_BYTES].copy_from_slice(&encoded);
        slots.write_all(&owner.0.to_le_bytes()).unwrap();
        slots.write_all(&property.to_le_bytes()).unwrap();
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0);
    slots.flush().unwrap();
    drop(image);
    let mut store = SqliteHeapStore::open(path).unwrap();
    store.commit(&batch).unwrap();
    drop(batch);
    validate_store_content(&store, &signature()).unwrap();
    store.close().unwrap();
}

fn report(phase: &str, events: Vec<TrialReadAccess>) {
    use TrialReadAccess::*;
    for event in events {
        let detail = match event {
            Header { owner, bytes } => {
                format!(r#""type":"header","owner":{owner},"bytes":{bytes}"#)
            }
            MapRow {
                owner,
                ordinal,
                bytes,
            } => format!(r#""type":"entry","owner":{owner},"ordinal":{ordinal},"bytes":{bytes}"#),
            MutableRow {
                owner,
                ordinal,
                bytes,
            } => {
                format!(
                    r#""type":"mutable-entry","owner":{owner},"ordinal":{ordinal},"bytes":{bytes}"#
                )
            }
            MutableOrder {
                owner,
                ordinal,
                bytes,
            } => {
                format!(
                    r#""type":"mutable-order","owner":{owner},"ordinal":{ordinal},"bytes":{bytes}"#
                )
            }
            SlotRecord { index, bytes } => {
                format!(r#""type":"slot","index":{index},"bytes":{bytes}"#)
            }
            SlotPage { page, bytes } => format!(r#""type":"page","page":{page},"bytes":{bytes}"#),
            SlotProjections { page, rows, bytes } => {
                format!(r#""type":"projections","page":{page},"rows":{rows},"bytes":{bytes}"#)
            }
            SlotPageLength { page } => format!(r#""type":"length","page":{page}"#),
            SlotKind { index } => format!(r#""type":"kind","index":{index}"#),
            SmallSection { id, bytes } => format!(r#""type":"section","id":{id},"bytes":{bytes}"#),
            ChunkExtent { extent, bytes } => {
                format!(r#""type":"chunk","extent":{extent},"bytes":{bytes}"#)
            }
            FreeSegment { segment, bytes } => {
                format!(r#""type":"free-segment","segment":{segment},"bytes":{bytes}"#)
            }
            FreeMembership { slot } => format!(r#""type":"free-membership","slot":{slot}"#),
            FreeSegmentMemberships { segment, rows } => {
                format!(r#""type":"free-segment-memberships","segment":{segment},"rows":{rows}"#)
            }
        };
        println!(r#"{{"phase":"{phase}",{detail}}}"#);
    }
}

fn probe(path: &Path, key: Option<u64>) {
    let source = key.map_or_else(
        || "41+1".to_owned(),
        |k| format!("var m; m.get({k})?.marker"),
    );
    let (code, names) = script(&source);
    let start = Instant::now();
    let store = SqliteHeapStore::open_trial_maps(path).unwrap();
    store.start_trial_read_trace();
    let shared = Rc::new(RefCell::new(store));
    let mut session = resume_from_store_lazy(shared.clone(), &trial_signature()).unwrap();
    limits(session.machine_mut());
    let open_trace = shared.borrow().take_trial_read_trace();
    shared.borrow().start_trial_read_trace();
    let attached = Instant::now();
    let outcome = catch_store_fault(|| {
        let vm = session.machine_mut();
        let linked = vm.relink_crank(&code, &names).unwrap();
        Ok(vm.run(&linked))
    })
    .unwrap();
    let finished = Instant::now();
    assert!(outcome.completed, "{:?}", outcome.halt);
    let stats = session.machine().slots().slot_record_residency().unwrap();
    let searches = session.machine().trial_map_searches();
    drop(session);
    let store = Rc::into_inner(shared).unwrap().into_inner();
    let delivery_trace = store.take_trial_read_trace();
    let counts = store.trial_read_counts();
    store.close().unwrap();
    let closed = Instant::now();
    report("open", open_trace);
    report("delivery", delivery_trace);
    println!(
        concat!(
            r#"{{"type":"outcome","result":"{}","openNs":{},"deliveryNs":{},"closeNs":{},"#,
            r#""logicalSearches":{},"keyReads":{},"rows":{},"fullScanSteps":{},"vmSteps":{},"updates":{},"cacheReads":{},"#,
            r#""denseBytes":{},"sparseBytes":{},"slotReads":{},"slotPages":{}}}"#
        ),
        outcome.result,
        (attached - start).as_nanos(),
        (finished - attached).as_nanos(),
        (closed - finished).as_nanos(),
        searches,
        counts.key_reads,
        counts.rows,
        counts.full_scan_steps,
        counts.vm_steps,
        counts.header_update_attempts + counts.entry_update_attempts + counts.owner_retire_attempts,
        stats.cache_reads,
        stats.dense_bookkeeping_bytes,
        stats.sparse_entry_bytes,
        stats.source_read_attempts,
        counts.slot_pages
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let path = Path::new(&args[2]);
    match args[1].as_str() {
        "seed" => seed(path, args[3].parse().unwrap(), Path::new(&args[4])),
        "convert" => {
            let mut store = SqliteHeapStore::open(path).unwrap();
            assert!(store.convert_trial_maps(&signature()).unwrap() > 0);
            store.close().unwrap();
        }
        "probe" => probe(path, Some(args[3].parse().unwrap())),
        "plain" => probe(path, None),
        _ => panic!("unknown operation"),
    }
}
