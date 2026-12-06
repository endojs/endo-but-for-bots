//! M4P2 fresh writer at each transition. Only the parent inspects raw database rows.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Limits, Program};
use ironhorse_snapshot::decode_slot;
use ironhorse_store_sqlite::SqliteHeapStore;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const CASES: [(&str, &str); 5] = [
    ("replace", "m.set(8,42); emit(new Uint8Array([m.get(8)]));"),
    ("delete", "emit(new Uint8Array([m.delete(12)]));"),
    ("insert", "m.set(9,55); emit(new Uint8Array([m.get(9)]));"),
    ("clear", "m.clear(); emit(new Uint8Array([m.size]));"),
    ("reuse", "m.set(8,77); emit(new Uint8Array([m.get(8)]));"),
];

fn child(path: &Path, size: u64, step: usize) {
    let seed = format!("globalThis.m=new Map(); for(let i=0;i<{size};++i) m.set(i*4,i+1);");
    let program = Program::compile_mutable(&CASES, 7, &seed).unwrap();
    let profile = program.profile();
    if step == 0 {
        let store = SqliteHeapStore::create_mutable_publication(path, profile).unwrap();
        let m =
            DeliveryMachine::create_indexed(store, program, Limits::default(), b"seed").unwrap();
        m.into_store().close().unwrap();
        return;
    }
    let store = SqliteHeapStore::open_mutable_publication(path, profile).unwrap();
    let mut m = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
    let case = CASES[step - 1].0;
    let receipt = m.deliver(step as u64, case, 1_000_000).unwrap();
    m.publish([step as u8; 16], case.as_bytes()).unwrap();
    let meta = m.committed_metadata().unwrap();
    assert_eq!(meta.frontier, step as u64);
    assert_eq!(meta.transaction, case.as_bytes());
    let store = m.into_store();
    let batch = store
        .read_indexed_publication_batch(profile, meta.head)
        .unwrap()
        .unwrap();
    assert_eq!(Some(batch.proof), meta.last_proof);
    assert_eq!(batch.effects.len(), 1);
    assert_eq!(batch.effects[0].tag, 7);
    assert_eq!(batch.effects[0].bytes, [[42, 1, 55, 0, 77][step - 1]]);
    let c = store.trial_read_counts();
    store.close().unwrap();
    let row = json!({"case":case,"size":size,"raw":receipt.raw,"rows":c.rows,"keys":c.key_reads,
        "ordered":c.order_reads,"projections":c.mutable_order_projections,"traced":c.trace_rows,
        "entryWrites":c.entry_update_attempts,"headerWrites":c.header_update_attempts,
        "puts":c.mutable_row_put_attempts,"deletes":c.mutable_row_delete_attempts,
        "controlWrites":c.mutable_control_update_attempts,"mapBytes":c.mutable_write_payload_bytes,
        "scans":c.full_scan_steps,"slotReads":c.slot_records,"steps":c.vm_steps,"logicalBytes":c.logical_bytes});
    println!("M4P2 {row}");
}

// These checks run after the measured child exits, never warming its connection.
fn audit(path: &Path, n: u64, step: usize) {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let h:(u64,u64,u64,u64,u64)=db.query_row(
        "SELECT generation,entry_count,next_ordinal,retained_rows,retained_bytes
         FROM mutable_map_header CROSS JOIN mutable_map_control WHERE id=1 AND mutable_map_header.namespace=1",
        [], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
    let (generation, count, next, retained) = [
        (0, n, n, n),
        (0, n, n, n),
        (0, n - 1, n, n - 1),
        (0, n, n + 1, n),
        (1, 0, n + 1, n),
        (1, 1, n + 2, n + 1),
    ][step];
    assert_eq!(h, (generation, count, next, retained, retained * 65));
    let point = |g: u64, o: u64| {
        db.query_row("SELECT key_slot,value_slot FROM mutable_map_row WHERE namespace=1 AND generation=? AND ordinal=?",
            [g,o], |r| {
                let slot = |i: usize| {
                    let s = decode_slot(r.get_ref(i).unwrap().as_blob().unwrap()).unwrap();
                    s.as_number().or_else(|| s.as_integer().map(f64::from)).unwrap()
                };
                Ok((slot(0),slot(1)))
            }).optional().unwrap()
    };
    assert_eq!(point(0, 2), Some((8., if step == 0 { 3. } else { 42. })));
    assert_eq!(point(0, 3), (step < 2).then_some((12., 4.)));
    assert_eq!(point(0, n), (step >= 3).then_some((9., 55.)));
    assert_eq!(point(1, n + 1), (step == 5).then_some((8., 77.)));
}

#[test]
#[ignore = "seeds one million entries and spawns a fresh writer per operation"]
fn mutable_point_matrix() {
    if let Some(path) = std::env::var_os("IH_M4P2_PATH") {
        child(
            path.as_ref(),
            std::env::var("IH_M4P2_SIZE").unwrap().parse().unwrap(),
            std::env::var("IH_M4P2_STEP").unwrap().parse().unwrap(),
        );
        return;
    }
    let mut small = Vec::new();
    for n in [1024u64, 1_000_000] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("points.db");
        for step in 0..=CASES.len() {
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "mutable_point_matrix",
                    "--show-output",
                ])
                .env("IH_M4P2_PATH", &path)
                .env("IH_M4P2_SIZE", n.to_string())
                .env("IH_M4P2_STEP", step.to_string())
                .output()
                .unwrap();
            let stdout = String::from_utf8(out.stdout).unwrap();
            assert!(
                out.status.success(),
                "{n} {step} {stdout} {}",
                String::from_utf8_lossy(&out.stderr)
            );
            audit(&path, n, step);
            if step == 0 {
                continue;
            }
            let mut reports = stdout.lines().filter_map(|l| l.strip_prefix("M4P2 "));
            let row: Value = serde_json::from_str(reports.next().unwrap()).unwrap();
            assert!(reports.next().is_none());
            println!("M4P2 {row}");
            assert_eq!(row["size"], n);
            assert_eq!(row["case"], CASES[step - 1].0);
            for key in ["ordered", "scans", "traced", "projections"] {
                assert_eq!(row[key], 0, "{row}");
            }
            assert_eq!(row["rows"], u64::from(step <= 2), "{row}");
            assert_eq!(row["keys"], u64::from(step != 4), "{row}");
            assert_eq!(row["entryWrites"], u64::from(step != 4), "{row}");
            assert_eq!(row["headerWrites"], u64::from(step != 1), "{row}");
            assert_eq!(row["puts"], u64::from(matches!(step, 1 | 3 | 5)));
            assert_eq!(row["deletes"], u64::from(step == 2));
            assert_eq!(row["controlWrites"], u64::from(matches!(step, 2 | 3 | 5)));
            assert_eq!(row["mapBytes"], [65, 56, 97, 32, 97][step - 1]);
            let raw = row["raw"].as_u64().unwrap();
            if n == 1024 {
                small.push(raw);
            } else {
                assert_eq!(
                    raw,
                    small[step - 1] + if step == 4 { 8 * (n - 1024) } else { 0 }
                );
            }
        }
    }
}

// Keep one iterator before the gap and move a second across it in the deleting group.
// The next process must cross the same gap through the committed ordinal index.
const CURSOR_STEPS: [(&str, &str, &[u8]); 7] = [
    (
        "create",
        "globalThis.a=m.values(); globalThis.b=m.values(); emit(new Uint8Array([1]));",
        &[1],
    ),
    (
        "first",
        "emit(new Uint8Array([a.next().value,b.next().value]));",
        &[1, 1],
    ),
    (
        "delete",
        "for(let i=1;i<=512;++i)m.delete(i); emit(new Uint8Array([a.next().value===514]));",
        &[1],
    ),
    ("gap", "emit(new Uint8Array([b.next().value===514]));", &[1]),
    (
        "clear",
        "m.clear(); m.set(7,78); emit(new Uint8Array([m.size]));",
        &[1],
    ),
    (
        "retired",
        "emit(new Uint8Array([a.next().value,a.next().done]));",
        &[78, 1],
    ),
    (
        "done",
        "emit(new Uint8Array([a.next().done,a.next().done]));",
        &[1, 1],
    ),
];

fn cursor_child(path: &Path, n: u64, step: usize) {
    let seed = format!("globalThis.m=new Map(); for(let i=0;i<{n};++i) m.set(i,i+1);");
    let scripts = CURSOR_STEPS.map(|(name, code, _)| (name, code));
    let program = Program::compile_cursor(&scripts, 7, &seed).unwrap();
    let profile = program.profile();
    if step == 0 {
        let store = SqliteHeapStore::create_cursor_publication(path, profile).unwrap();
        DeliveryMachine::create_indexed(store, program, Limits::default(), b"seed")
            .unwrap()
            .into_store()
            .close()
            .unwrap();
        return;
    }
    let store = SqliteHeapStore::open_cursor_publication(path, profile).unwrap();
    let mut m = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
    let (name, _, expected) = CURSOR_STEPS[step - 1];
    let receipt = m.deliver(step as u64, name, 1_000_000).unwrap();
    m.publish([step as u8; 16], name.as_bytes()).unwrap();
    let meta = m.committed_metadata().unwrap();
    assert_eq!(meta.frontier, step as u64);
    assert_eq!(meta.transaction, name.as_bytes());
    let store = m.into_store();
    let batch = store
        .read_indexed_publication_batch(profile, meta.head)
        .unwrap()
        .unwrap();
    assert_eq!(Some(batch.proof), meta.last_proof);
    assert_eq!(batch.effects.len(), 1);
    assert_eq!(batch.effects[0].tag, 7);
    assert_eq!(batch.effects[0].bytes, expected);
    let c = store.trial_read_counts();
    store.close().unwrap();
    let row = json!({"case": name, "size": n, "raw":receipt.raw, "ordered":c.order_reads,
        "keys":c.key_reads,"rows":c.rows,"projections":c.mutable_order_projections,
        "writes":c.entry_update_attempts, "scans":c.full_scan_steps, "trace":c.trace_rows,
        "slots":c.slot_records,"steps":c.vm_steps,"logicalBytes":c.logical_bytes});
    println!("M4C1 {row}");
    // Includes open, projection at publication and proof lookup.
    assert_eq!((c.full_scan_steps, c.trace_rows), (0, 0));
    assert_eq!(c.order_reads, [0, 2, 1025, 1, 0, 1, 0][step - 1]);
    assert_eq!(
        c.mutable_order_projections,
        if step == 3 { 1024 } else { 0 }
    );
    assert_eq!(c.rows, [0, 2, 513, 1, 0, 1, 0][step - 1]);
    assert_eq!(c.key_reads, if step == 3 { 512 } else { 0 });
    assert_eq!(c.entry_update_attempts, [0, 0, 512, 0, 1, 0, 0][step - 1]);
}

#[test]
#[ignore = "seeds one million entries and respawns across sparse cursor transitions"]
fn cursor_matrix() {
    if let Some(path) = std::env::var_os("IH_M4C1_PATH") {
        cursor_child(
            path.as_ref(),
            std::env::var("IH_M4C1_N").unwrap().parse().unwrap(),
            std::env::var("IH_M4C1_STEP").unwrap().parse().unwrap(),
        );
        return;
    }
    let mut small = Vec::new();
    for n in [1024u64, 1_000_000] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cursor.db");
        for step in 0..=CURSOR_STEPS.len() {
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "cursor_matrix", "--show-output"])
                .env("IH_M4C1_PATH", &path)
                .env("IH_M4C1_N", n.to_string())
                .env("IH_M4C1_STEP", step.to_string())
                .output()
                .unwrap();
            let stdout = String::from_utf8(out.stdout).unwrap();
            assert!(
                out.status.success(),
                "{n} {step} {stdout} {}",
                String::from_utf8_lossy(&out.stderr)
            );
            if step == 0 {
                continue;
            }
            let mut reports = stdout.lines().filter_map(|l| l.strip_prefix("M4C1 "));
            let row: Value = serde_json::from_str(reports.next().unwrap()).unwrap();
            assert!(reports.next().is_none());
            println!("M4C1 {row}");
            assert_eq!(row["size"], n);
            assert_eq!(row["case"], CURSOR_STEPS[step - 1].0);
            let raw = row["raw"].as_u64().unwrap();
            if n == 1024 {
                small.push(raw);
            } else {
                assert_eq!(
                    raw,
                    small[step - 1] + if step == 5 { 8 * (n - 1024) } else { 0 }
                );
            }
        }
    }
}
