//! M4P1 fresh-process control. The parent alone holds the offline marker oracle.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::decode_slot;
use ironhorse_store_sqlite::{trial_map::TrialReadAccess, SqliteHeapStore};
use ironhorse_vm::{Kind, Payload, SlotIndex};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

const BASE: usize = 1 << 40;
const CASES: [&str; 7] = [
    "first", "middle", "last", "sample", "gap", "outside", "plain",
];

fn ordinal(size: usize, case: &str) -> Option<usize> {
    match case {
        "first" => Some(0),
        "middle" => Some(size / 2),
        "last" => Some(size - 1),
        "sample" => Some(0x57461usize % size),
        "gap" | "outside" | "plain" => None,
        _ => panic!("unknown case"),
    }
}

fn program(size: usize) -> Program {
    let seed = format!(
        r#"
        globalThis.m = new Map();
        let x = 0x57ab376d;
        for(let i=0; i<{size}; ++i) {{
            x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
            m.set({BASE} + 4*i, {{marker:x}});
        }}"#
    );
    let entries: Vec<_> = CASES
        .iter()
        .map(|&case| {
            let key = match case {
                "plain" => return (case, "6 * 7;".to_owned()),
                "gap" => BASE + 2,
                "outside" => BASE + size * 4,
                _ => BASE + ordinal(size, case).unwrap() * 4,
            };
            (
                case,
                format!(
                    r#"
            const v = globalThis.m.get({key});
            if (v === undefined) emit(new Uint8Array([0]));
            else {{
                const n=v.marker;
                emit(new Uint8Array([n & 255, (n >>> 8) & 255, (n >>> 16) & 255, n >>> 24]));
            }}"#
                ),
            )
        })
        .collect();
    let catalog: Vec<_> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
    Program::compile_indexed(&catalog, 7, &seed).unwrap()
}

// Check the entire closed fixture in a different process from each probe.
// Keep a slot-to-ordinal map out of the worker's address space.
fn audit(path: &Path, size: usize) -> (Vec<Option<usize>>, Vec<u32>) {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut slots = db
        .prepare("SELECT slot,bytes FROM trial_slot_record ORDER BY slot")
        .unwrap();
    let mut values = vec![];
    let mut rows = slots.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        assert_eq!(row.get::<_, usize>(0).unwrap(), values.len());
        values.push(decode_slot(row.get_ref(1).unwrap().as_blob().unwrap()).unwrap());
    }
    let mut body = vec![None; values.len()];
    let mut entries = db
        .prepare("SELECT ordinal,key_slot,value_slot FROM trial_map_row ORDER BY owner,ordinal")
        .unwrap();
    let mut rows = entries.query([]).unwrap();
    let mut x = 0x57ab376du32;
    let mut markers = Vec::with_capacity(size);
    for i in 0..size {
        let row = rows.next().unwrap().unwrap();
        assert_eq!(row.get::<_, usize>(0).unwrap(), i);
        let slot =
            |column: usize| decode_slot(row.get_ref(column).unwrap().as_blob().unwrap()).unwrap();
        assert_eq!(slot(1).as_number(), Some((BASE + 4 * i) as f64));
        let Payload::Reference(object) = slot(2).value else {
            panic!("expected reference")
        };
        let instance = values[object.0 as usize];
        assert_eq!(instance.kind, Kind::Instance);
        let property = instance.next.0 as usize;
        assert!(body[object.0 as usize].replace(i).is_none());
        assert!(body[property].replace(i).is_none());
        assert_eq!(values[property].next, SlotIndex::NULL);
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        match values[property].value {
            Payload::Integer(n) => assert_eq!(i64::from(n), i64::from(x)),
            Payload::Number(n) => assert_eq!(n, f64::from(x)),
            _ => panic!("expected marker number"),
        }
        markers.push(x);
    }
    assert!(rows.next().unwrap().is_none());
    (body, markers)
}

fn child(path: &Path, size: usize, case: &str) {
    let started = Instant::now();
    let scripts = program(size);
    let profile = scripts.profile();
    if case == "seed" {
        let store = SqliteHeapStore::create_indexed_publication(path, profile).unwrap();
        let machine =
            DeliveryMachine::create_indexed(store, scripts, Limits::default(), b"seed").unwrap();
        assert_eq!(machine.committed_metadata().unwrap().frontier, 0);
        machine.into_store().close().unwrap();
        return;
    }
    let store = SqliteHeapStore::open_indexed_publication(path, profile).unwrap();
    store.start_trial_read_trace();
    let mut machine = DeliveryMachine::resume_indexed(store, scripts, Limits::default()).unwrap();
    let attached = started.elapsed();
    let receipt = machine.deliver(1, case, 1_000_000).unwrap();
    let quiet = started.elapsed();
    assert_eq!(machine.committed_metadata().unwrap().frontier, 0);
    machine.publish([1; 16], b"published").unwrap();
    let meta = machine.committed_metadata().unwrap();
    assert_eq!(meta.frontier, 1);
    assert_eq!(meta.transaction, b"published");
    let store = machine.into_store();
    let batch = store
        .read_indexed_publication_batch(profile, meta.head)
        .unwrap();
    let bytes = if case == "plain" {
        assert!(batch.is_none());
        vec![]
    } else {
        let batch = batch.unwrap();
        assert_eq!(Some(batch.proof), meta.last_proof);
        assert_eq!(batch.effects.len(), 1);
        assert_eq!(batch.effects[0].tag, 7);
        batch.effects[0].bytes.clone()
    };
    let counts = store.trial_read_counts();
    let accesses = store.take_trial_read_trace();
    store.close().unwrap();
    let elapsed = started.elapsed();
    let mut slots = vec![];
    let mut pages = vec![];
    let mut projected = vec![];
    let mut selected = vec![];
    for access in accesses {
        match access {
            TrialReadAccess::SlotRecord { index, .. } => slots.push(index),
            TrialReadAccess::SlotPage { page, bytes } => pages.push((page, bytes)),
            TrialReadAccess::SlotProjections { page, rows, .. } => projected.push((page, rows)),
            TrialReadAccess::MapRow { ordinal, .. } => selected.push(ordinal),
            _ => {}
        }
    }
    assert_eq!(slots.len() as u64, counts.slot_records);
    // Canonical checks run in the write transaction after the delivery's
    // point reads and checkpoint preparation.
    let patch_slots = slots.split_off(slots.len() - counts.slot_patch_records as usize);
    let report = json!({"size":size,"case":case,"slots":slots,"patchSlots":patch_slots,"pages":pages,"projected":projected,"selected":selected,
        "marker":bytes,"keys":counts.key_reads,"rows":counts.rows,"order":counts.order_reads,
        "scans":counts.full_scan_steps,"headerWrites":counts.header_update_attempts,
        "entryWrites":counts.entry_update_attempts,"retire":counts.owner_retire_attempts,
        "projectionRows":counts.slot_projection_rows,"raw":receipt.raw,
        "attachUs":attached.as_micros(),"deliverUs":(quiet-attached).as_micros(),
        "remainderUs":(elapsed-quiet).as_micros()});
    println!("M4P1 {report}");
}

fn run(path: &Path, size: usize, case: &str) -> Option<Value> {
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "indexed_wake_matrix", "--ignored", "--nocapture"])
        .env("IH_M4P_PATH", path)
        .env("IH_M4P_SIZE", size.to_string())
        .env("IH_M4P_CASE", case)
        .output()
        .unwrap();
    assert!(result.status.success(), "{size} {case} {:?}", result);
    let out = String::from_utf8(result.stdout).unwrap();
    let report = out.lines().find_map(|line| line.strip_prefix("M4P1 "));
    assert_eq!(report.is_none(), case == "seed");
    report.map(|line| serde_json::from_str(line).unwrap())
}

#[test]
#[ignore = "explicit process and disk workload, run with --release"]
fn indexed_wake_matrix() {
    if let Some(path) = std::env::var_os("IH_M4P_PATH") {
        child(
            path.as_ref(),
            std::env::var("IH_M4P_SIZE").unwrap().parse().unwrap(),
            &std::env::var("IH_M4P_CASE").unwrap(),
        );
        return;
    }
    let mut charges = BTreeMap::new();
    for size in [1_024, 1_000_000] {
        let dir = tempfile::tempdir().unwrap();
        let seed = dir.path().join("seed.sqlite");
        run(&seed, size, "seed");
        let (body, markers) = audit(&seed, size);
        for case in CASES {
            let path = dir.path().join(format!("{case}.sqlite"));
            // Opening the audit reader may leave recovery sidecars. Clone
            // the closed file set before opening the fresh probe process.
            std::fs::copy(&seed, &path).unwrap();
            for ext in ["sqlite-wal", "sqlite-shm", "sqlite-journal"] {
                let source = seed.with_extension(ext);
                if source.exists() {
                    std::fs::copy(source, path.with_extension(ext)).unwrap();
                }
            }
            let mut r = run(&path, size, case).unwrap();
            let expected = ordinal(size, case);
            let slots = r.as_object_mut().unwrap().remove("slots").unwrap();
            let slots = slots.as_array().unwrap();
            let touched: Vec<_> = slots
                .iter()
                .filter_map(|index| {
                    body.get(index.as_u64().unwrap() as usize)
                        .copied()
                        .flatten()
                })
                .collect();
            r["slotReads"] = json!(slots.len());
            r["bodies"] = json!(touched);
            println!("M4P1 {r}");
            assert_eq!(
                touched,
                expected
                    .into_iter()
                    .flat_map(|n| [n, n])
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                r["selected"],
                json!(expected.into_iter().collect::<Vec<_>>())
            );
            // An emitting delivery appends to the old tail. The patch
            // reads its edge projections without transferring the page body.
            let width = ironhorse_snapshot::SLOTS_PER_PAGE as usize;
            let tail = body.len() % width;
            let projections = if case != "plain" && tail != 0 {
                vec![(body.len() / width, tail)]
            } else {
                vec![]
            };
            assert_eq!(r["pages"], json!([]));
            assert_eq!(r["projected"], json!(projections));
            assert_eq!(r["projectionRows"], tail * usize::from(case != "plain"));
            assert_eq!(r["patchSlots"], json!([]));
            let marker = match expected {
                Some(i) => markers[i].to_le_bytes().to_vec(),
                None if case == "plain" => vec![],
                None => vec![0],
            };
            assert_eq!(r["marker"], json!(marker));
            assert_eq!(r["keys"], u64::from(case != "plain"));
            assert_eq!(r["rows"], u64::from(expected.is_some()));
            for key in ["order", "scans", "headerWrites", "entryWrites", "retire"] {
                assert_eq!(r[key], 0, "{case} {key}");
            }
            if let Some(previous) = charges.insert(case, r["raw"].clone()) {
                assert_eq!(r["raw"], previous);
            }
        }
    }
}
