//! M4R1 fresh-process control. The parent alone holds the offline marker oracle.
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

const CASES: [&str; 8] = [
    "first", "middle", "last", "sample", "miss", "plain", "edit", "alias",
];

fn ordinal(size: usize, case: &str) -> Option<usize> {
    match case {
        "first" => Some(0),
        "middle" => Some(size / 2),
        "last" => Some(size - 1),
        "sample" | "edit" | "alias" => Some(0x57461usize % size),
        "miss" | "plain" => None,
        _ => panic!("unknown case"),
    }
}

fn program(size: usize) -> Program {
    program_with_entries(size, &[])
}

fn program_with_entries(size: usize, additional: &[(&str, &str)]) -> Program {
    let seed = format!(
        r#"
        globalThis.m = new Map();
        let x = 0x57ab376d;
        for (let i=0; i<{size}; ++i) {{
            x = (Math.imul(x, 1664525) + 1013904223) >>> 0;
            const key = {{id:1}};
            const value = {{marker:x}};
            m.set(key, value);
            if (i === 0) globalThis.first = key;
            if (i === {middle}) globalThis.middle = key;
            if (i === {last}) globalThis.last = key;
            if (i === {sample}) {{
                globalThis.sample = key;
                globalThis.saved = value;
            }}
        }}"#,
        middle = size / 2,
        last = size - 1,
        sample = ordinal(size, "sample").unwrap()
    );
    let entries: Vec<_> = CASES
        .iter()
        .map(|&case| {
            let expr = match case {
                "plain" => return (case, "6 * 7;".to_owned()),
                "miss" => "m.get({id:1})".to_owned(),
                "edit" => "m.get(sample)".to_owned(),
                "alias" => "saved".to_owned(),
                key => format!("m.get({key})"),
            };
            let update = if case == "edit" {
                "v.marker = (v.marker + 1) >>> 0;"
            } else {
                ""
            };
            (
                case,
                format!(
                    r#"{{
            const v = {expr};
            if (v === undefined) emit(new Uint8Array([0]));
            else {{
                {update}
                const n=v.marker;
                emit(new Uint8Array([n & 255, (n >>> 8) & 255, (n >>> 16) & 255, n >>> 24]));
            }}
        }}"#
                ),
            )
        })
        .collect();
    let catalog: Vec<_> = entries
        .iter()
        .map(|(k, v)| (*k, v.as_str()))
        .chain(additional.iter().copied())
        .collect();
    Program::compile_reference(&catalog, 7, &seed).unwrap()
}

#[test]
fn persisted_guest_root_preserves_indexed_map_identity_after_reopen() {
    persisted_guest_root_preserves_identity(1_024);
}

#[test]
#[ignore = "explicit disk workload, run with --release"]
fn million_entry_guest_root_preserves_indexed_map_identity_after_reopen() {
    persisted_guest_root_preserves_identity(1_000_000);
}

fn persisted_guest_root_preserves_identity(size: usize) {
    let program = || {
        program_with_entries(
            size,
            &[
                (
                    "retain",
                    "globalThis.retained = m.get(sample); \
                     if (retained === saved) emit(new Uint8Array([1]));",
                ),
                (
                    "observe",
                    "if (retained !== saved) throw new Error('restore lost identity'); \
                     const n = retained.marker; \
                     emit(new Uint8Array([n & 255, (n >>> 8) & 255, (n >>> 16) & 255, n >>> 24]));",
                ),
            ],
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("guest-root.sqlite");
    let scripts = program();
    let profile = scripts.profile();
    let store = SqliteHeapStore::create_reference_publication(&path, profile).unwrap();
    DeliveryMachine::create_indexed(store, scripts, Limits::default(), b"seed")
        .unwrap()
        .into_store()
        .close()
        .unwrap();
    let store = SqliteHeapStore::open_reference_publication(&path, profile).unwrap();
    let mut writer = DeliveryMachine::resume_indexed(store, program(), Limits::default()).unwrap();
    writer.deliver(1, "retain", 1_000_000).unwrap();
    writer.publish([1; 16], b"retain").unwrap();
    let committed = writer.committed_metadata().unwrap();
    assert_eq!(committed.frontier, 1);
    let store = writer.into_store();
    let batch = store
        .read_indexed_publication_batch(profile, committed.head)
        .unwrap()
        .unwrap();
    assert_eq!(Some(batch.proof), committed.last_proof);
    assert_eq!(batch.effects.len(), 1);
    assert_eq!(batch.effects[0].tag, 7);
    assert_eq!(batch.effects[0].bytes, [1]);
    let counts = store.trial_read_counts();
    assert_eq!(
        (counts.key_reads, counts.rows, counts.order_reads),
        (1, 1, 0)
    );
    store.close().unwrap();

    let store = SqliteHeapStore::open_reference_publication(&path, profile).unwrap();
    let mut reader = DeliveryMachine::resume_indexed(store, program(), Limits::default()).unwrap();
    assert_eq!(reader.committed_metadata().unwrap().head, committed.head);
    reader.deliver(2, "observe", 1_000_000).unwrap();
    reader.publish([2; 16], b"observe").unwrap();
    let observed = reader.committed_metadata().unwrap();
    assert_eq!(observed.frontier, 2);
    let store = reader.into_store();
    let batch = store
        .read_indexed_publication_batch(profile, observed.head)
        .unwrap()
        .unwrap();
    let marker = (0..=ordinal(size, "sample").unwrap()).fold(0x57ab376du32, |x, _| {
        x.wrapping_mul(1664525).wrapping_add(1013904223)
    });
    assert_eq!(Some(batch.proof), observed.last_proof);
    assert_eq!(batch.effects.len(), 1);
    assert_eq!(batch.effects[0].tag, 7);
    assert_eq!(batch.effects[0].bytes, marker.to_le_bytes());
    let counts = store.trial_read_counts();
    assert_eq!(
        (counts.key_reads, counts.rows, counts.order_reads),
        (0, 0, 0)
    );
    assert_eq!(counts.full_scan_steps, 0);
    store.close().unwrap();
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
        .prepare("SELECT ordinal,key_slot,value_slot FROM mutable_map_row ORDER BY ordinal")
        .unwrap();
    let mut rows = entries.query([]).unwrap();
    let mut x = 0x57ab376du32;
    let mut markers = Vec::with_capacity(size);
    for i in 0..size {
        let row = rows.next().unwrap().unwrap();
        assert_eq!(row.get::<_, usize>(0).unwrap(), i);
        let slot =
            |column: usize| decode_slot(row.get_ref(column).unwrap().as_blob().unwrap()).unwrap();
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        for (column, expected) in [(1, 1), (2, x)] {
            let Payload::Reference(object) = slot(column).value else {
                panic!("expected reference")
            };
            let instance = values[object.0 as usize];
            assert_eq!(instance.kind, Kind::Instance);
            let property = instance.next.0 as usize;
            // Distinguish key and value, and each instance from its single property.
            let base = 4 * i + 2 * (column - 1);
            assert!(body[object.0 as usize].replace(base).is_none());
            assert!(body[property].replace(base + 1).is_none());
            assert_eq!(values[property].next, SlotIndex::NULL);
            match values[property].value {
                Payload::Integer(n) => assert_eq!(i64::from(n), i64::from(expected)),
                Payload::Number(n) => assert_eq!(n, f64::from(expected)),
                _ => panic!("expected number"),
            }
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
        let store = SqliteHeapStore::create_reference_publication(path, profile).unwrap();
        let machine =
            DeliveryMachine::create_indexed(store, scripts, Limits::default(), b"seed").unwrap();
        assert_eq!(machine.committed_metadata().unwrap().frontier, 0);
        machine.into_store().close().unwrap();
        return;
    }
    let store = SqliteHeapStore::open_reference_publication(path, profile).unwrap();
    store.start_trial_read_trace();
    let mut machine = DeliveryMachine::resume_indexed(store, scripts, Limits::default()).unwrap();
    let attached = started.elapsed();
    let input = if case == "alias" { 2 } else { 1 };
    let receipt = machine.deliver(input, case, 1_000_000).unwrap();
    let quiet = started.elapsed();
    assert_eq!(machine.committed_metadata().unwrap().frontier, input - 1);
    machine.publish([input as u8; 16], b"published").unwrap();
    let meta = machine.committed_metadata().unwrap();
    assert_eq!(meta.frontier, input);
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
    let mut kinds = vec![];
    for access in accesses {
        match access {
            TrialReadAccess::SlotRecord { index, .. } => slots.push(index),
            TrialReadAccess::SlotPage { page, bytes } => pages.push((page, bytes)),
            TrialReadAccess::SlotProjections { page, rows, .. } => projected.push((page, rows)),
            TrialReadAccess::SlotKind { index } => kinds.push(index),
            TrialReadAccess::MutableRow { ordinal, .. } => selected.push(ordinal),
            _ => {}
        }
    }
    assert_eq!(slots.len() as u64, counts.slot_records);
    // Canonical checks run in the write transaction after the delivery's
    // point reads and checkpoint preparation.
    let patch_slots = slots.split_off(slots.len() - counts.slot_patch_records as usize);
    let report = json!({"size":size,"case":case,"slots":slots,"patchSlots":patch_slots,"pages":pages,"projected":projected,"selected":selected,
        "marker":bytes,"kinds":kinds,"trace":counts.trace_rows,
        "kindReads":counts.slot_kind_reads,"kindRows":counts.slot_kind_projections,
        "controlWrites":counts.mutable_control_update_attempts,
        "puts":counts.mutable_row_put_attempts,"deletes":counts.mutable_row_delete_attempts,
        "mapBytes":counts.mutable_write_payload_bytes,"steps":counts.vm_steps,"logicalBytes":counts.logical_bytes,"keys":counts.key_reads,"rows":counts.rows,"order":counts.order_reads,
        "scans":counts.full_scan_steps,"headerWrites":counts.header_update_attempts,
        "entryWrites":counts.entry_update_attempts,"retire":counts.owner_retire_attempts,
        "projectionRows":counts.slot_projection_rows,"raw":receipt.raw,
        "attachUs":attached.as_micros(),"deliverUs":(quiet-attached).as_micros(),
        "remainderUs":(elapsed-quiet).as_micros()});
    println!("M4R1 {report}");
}

fn run(path: &Path, size: usize, case: &str) -> Option<Value> {
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "reference_wake_matrix",
            "--ignored",
            "--nocapture",
        ])
        .env("IH_M4R_PATH", path)
        .env("IH_M4R_SIZE", size.to_string())
        .env("IH_M4R_CASE", case)
        .output()
        .unwrap();
    assert!(result.status.success(), "{size} {case} {:?}", result);
    let out = String::from_utf8(result.stdout).unwrap();
    let report = out.lines().find_map(|line| line.strip_prefix("M4R1 "));
    assert_eq!(report.is_none(), case == "seed");
    report.map(|line| serde_json::from_str(line).unwrap())
}

#[test]
#[ignore = "explicit process and disk workload, run with --release"]
fn reference_wake_matrix() {
    if let Some(path) = std::env::var_os("IH_M4R_PATH") {
        child(
            path.as_ref(),
            std::env::var("IH_M4R_SIZE").unwrap().parse().unwrap(),
            &std::env::var("IH_M4R_CASE").unwrap(),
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
            let path = dir.path().join(if case == "alias" {
                "edit.sqlite".to_owned()
            } else {
                format!("{case}.sqlite")
            });
            if case != "alias" {
                // Opening the audit reader may leave recovery sidecars. Clone
                // the closed file set before opening the fresh probe process.
                std::fs::copy(&seed, &path).unwrap();
                for ext in ["sqlite-wal", "sqlite-shm", "sqlite-journal"] {
                    let source = seed.with_extension(ext);
                    if source.exists() {
                        std::fs::copy(source, path.with_extension(ext)).unwrap();
                    }
                }
            }
            let total = if case == "alias" {
                let db =
                    Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
                db.query_row("SELECT MAX(slot)+1 FROM trial_slot_record", [], |row| {
                    row.get::<_, usize>(0)
                })
                .unwrap()
            } else {
                body.len()
            };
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
            let refs: Vec<_> = r["kinds"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|n| body[n.as_u64().unwrap() as usize])
                .collect();
            r["referenceKinds"] = json!(refs);
            println!("M4R1 {r}");
            let selected = expected.filter(|_| case != "alias");
            assert_eq!(r["kindReads"], 2 * usize::from(selected.is_some()));
            assert_eq!(r["kindRows"], r["kindReads"]);
            assert_eq!(r["kinds"].as_array().unwrap().len(), refs.len());
            assert_eq!(
                refs,
                selected
                    .into_iter()
                    .flat_map(|n| [4 * n, 4 * n + 2])
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                touched,
                expected
                    .into_iter()
                    .flat_map(|n| [4 * n + 2, 4 * n + 3])
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                r["selected"],
                json!(selected.into_iter().collect::<Vec<_>>())
            );
            // An emitting delivery appends to the old tail. The edit
            // also changes the marker slot in the seed fixture. Only that
            // old canonical record is read, plus edge projections for the
            // affected pages.
            let width = ironhorse_snapshot::SLOTS_PER_PAGE as usize;
            let mut projections = BTreeMap::new();
            let mut patch_slots = vec![];
            if case == "edit" {
                let marker = 4 * expected.unwrap() + 3;
                let slot = body
                    .iter()
                    .position(|&class| class == Some(marker))
                    .unwrap();
                let page = slot / width;
                projections.insert(page, width.min(total - page * width));
                patch_slots.push(slot);
            }
            if case != "plain" && total % width != 0 {
                projections.insert(total / width, total % width);
            }
            assert_eq!(r["pages"], json!([]));
            assert_eq!(
                r["projected"],
                json!(projections.iter().collect::<Vec<_>>())
            );
            assert_eq!(r["projectionRows"], projections.values().sum::<usize>());
            assert_eq!(r["patchSlots"], json!(patch_slots));
            let marker = match expected {
                Some(i) => markers[i]
                    .wrapping_add(u32::from(matches!(case, "edit" | "alias")))
                    .to_le_bytes()
                    .to_vec(),
                None if case == "plain" => vec![],
                None => vec![0],
            };
            assert_eq!(r["marker"], json!(marker));
            assert_eq!(r["keys"], u64::from(!matches!(case, "plain" | "alias")));
            assert_eq!(r["rows"], u64::from(selected.is_some()));
            for key in [
                "order",
                "scans",
                "headerWrites",
                "entryWrites",
                "retire",
                "trace",
                "puts",
                "deletes",
                "mapBytes",
                "controlWrites",
            ] {
                assert_eq!(r[key], 0, "{case} {key}");
            }
            let work = (r["raw"].clone(), slots.len());
            if let Some(previous) = charges.insert(case, work.clone()) {
                assert_eq!(work, previous);
            }
        }
    }
}
