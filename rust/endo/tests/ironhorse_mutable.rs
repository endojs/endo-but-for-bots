//! Real guest mutations through the M4P2 consumer and both publication stores.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryReceipt;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

const INIT: &str = "globalThis.m = new Map([[1,11],[2,22],[3,33]]); globalThis.alias = m;";
const FUEL: u64 = 1_000_000_000;
const SCRIPTS: &[(&str, &str)] = &[
    (
        "A",
        r#"if (alias.set(2,42) !== m || !m.delete(1) || m.delete(1)) throw 1;
      m.set(4,44); emit(new Uint8Array([alias.size, m.get(2), m.get(4)]));"#,
    ),
    (
        "B",
        r#"if (m.size !== 3 || alias.has(1) || m.get(2)!==42 || m.get(4)!==44) throw 2;
      m.clear(); alias.set(1,71); emit(new Uint8Array([m.size,m.get(1)]));
      for (let i=0; i<3000; ++i) {}"#,
    ),
    (
        "inspect",
        "emit(new Uint8Array([m.size,alias.get(1),m.has(2),m.has(3),m.has(4)]));",
    ),
    ("unsupported", "try { m.set('bad', 0); } catch (_) {}"),
    ("clear", "m.clear();"),
    ("reinsert", "m.set(1,77);"),
    ("quiet", "0;"),
    (
        "own",
        "m.x=9; for (const k in m) {emit(new Uint8Array([m[k]])); break;}",
    ),
    ("read_own", "emit(new Uint8Array([alias.x,m.get(2)]));"),
    ("fits", "emit(new Uint8Array(4194296));"),
    ("too_big", "m.clear(); emit(new Uint8Array(4194297));"),
    ("set9", "m.set(9,91);"),
    ("delete9", "m.delete(9);"),
    (
        "numeric",
        r#"
        m.set(-0, undefined); m.set(NaN, 61);
        if (!m.has(0) || m.get(0) !== undefined) throw 1;
        m.set(+0, false); m.set(0/0, 62);
        Promise.resolve().then(() => {
          alias.set(3, null);
          emit(new Uint8Array([m.size,m.get(NaN),m.get(0)===false,m.get(3)===null]));
        });"#,
    ),
    (
        "numeric_read",
        "emit(new Uint8Array([m.size,m.get(NaN),m.get(0)===false,m.get(3)===null]));",
    ),
    ("reference", "try { m.set(1,{}); } catch (_) {}"),
    ("iterator", "try { m.entries().next(); } catch (_) {}"),
    ("spread", "try { [...m]; } catch (_) {}"),
    ("loop", "try { for (const x of m) { break; } } catch (_) {}"),
    ("each", "try { m.forEach(function () {}); } catch (_) {}"),
    ("over", "for(let i=0;i<4097;++i) m.delete(999);"),
];
fn catalog() -> Program {
    Program::compile_mutable(SCRIPTS, 7, INIT).unwrap()
}

#[test]
fn mutable_catalog_and_backings_are_explicit() {
    let mut m = create(MemoryStore::new_mutable_publication());
    m.deliver(1, "A", FUEL).unwrap();
    assert!(matches!(
        m.deliver(2, "too_big", FUEL),
        Err(Error::Capacity(_))
    ));
    assert_eq!(m.usage().inputs, 1);
    m.publish([1; 16], b"prefix").unwrap();
    assert_eq!(outputs(&m), [vec![3, 42, 44]]);
    m.deliver(2, "fits", FUEL).unwrap();
    assert!(matches!(m.publish([2; 16], &[0]), Err(Error::Capacity(_))));
    assert_eq!(m.committed_metadata().unwrap().frontier, 1);
    assert_eq!(m.usage().inputs, 1);
    m.publish([3; 16], b"").unwrap();
    assert_eq!(outputs(&m)[1].len(), 4 * 1024 * 1024 - 8);
    let program = catalog();
    let old = Program::compile_indexed(SCRIPTS, 7, INIT).unwrap();
    assert_ne!(program.profile(), old.profile());
    assert!(
        DeliveryMachine::create_indexed(MemoryStore::new(), program, Limits::default(), b"")
            .is_err()
    );
    assert!(DeliveryMachine::create_indexed(
        MemoryStore::new_mutable_publication(),
        old,
        Limits::default(),
        b""
    )
    .is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mutable.db");
    let store = SqliteHeapStore::create_mutable_publication(&path, catalog().profile()).unwrap();
    drop(DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"seed").unwrap());
    assert!(SqliteHeapStore::open_indexed_publication(&path, catalog().profile()).is_err());
    assert!(SqliteHeapStore::open_mutable_publication(&path, [19; 32]).is_err());
}

fn create<S: HeapStore + 'static>(store: S) -> DeliveryMachine<S> {
    DeliveryMachine::create_indexed(store, catalog(), Limits::default(), b"seed").unwrap()
}
fn resume<S: HeapStore + 'static>(store: S) -> DeliveryMachine<S> {
    DeliveryMachine::resume_indexed(store, catalog(), Limits::default()).unwrap()
}
fn sqlite(path: &Path) -> SqliteHeapStore {
    SqliteHeapStore::create_mutable_publication(path, catalog().profile()).unwrap()
}
fn reopen(path: &Path) -> SqliteHeapStore {
    SqliteHeapStore::open_mutable_publication(path, catalog().profile()).unwrap()
}
fn outputs<S: HeapStore>(m: &DeliveryMachine<S>) -> Vec<Vec<u8>> {
    m.committed()
        .unwrap()
        .pending
        .into_iter()
        .flat_map(|batch| {
            batch.effects.into_iter().map(|e| {
                assert_eq!(e.tag, 7);
                e.bytes
            })
        })
        .collect()
}

fn rollback<S: HeapStore + 'static>(store: S, reopen: impl Fn(S) -> S) -> Vec<DeliveryReceipt> {
    let mut m = create(store);
    let seed = m.committed().unwrap();
    let a = m.deliver(1, "A", FUEL).unwrap();
    let b = m.deliver(2, "B", FUEL).unwrap();
    assert_eq!(m.committed().unwrap(), seed);
    m.abort().unwrap();
    let mut m = resume(reopen(m.into_store()));
    assert_eq!(m.committed().unwrap(), seed);
    assert_eq!(m.deliver(1, "A", FUEL).unwrap(), a);
    assert!(matches!(
        m.deliver(2, "B", b.whole - 1),
        Err(Error::Fuel { remaining: 0, .. })
    ));
    assert_eq!(m.usage().replay_executions, 1);
    assert_eq!(m.usage().inputs, 1);
    assert_eq!(m.usage().output_records, 1);
    assert_eq!(m.committed().unwrap(), seed);
    let exact = m.deliver(2, "B", b.whole).unwrap();
    assert_eq!(
        (exact.raw, exact.whole, exact.remaining),
        (b.raw, b.whole, 0)
    );
    m.publish([1; 16], b"A+B").unwrap();
    let saved = m.committed().unwrap();
    assert_eq!(saved.frontier, 2);
    assert_eq!(saved.transaction, b"A+B");
    assert_eq!(saved.pending.len(), 1);
    assert_eq!(outputs(&m), [vec![3, 42, 44], vec![1, 71]]);
    let mut m = resume(reopen(m.into_store()));
    assert_eq!(m.committed().unwrap(), saved);
    let inspect = m.deliver(3, "inspect", FUEL).unwrap();
    m.publish([2; 16], b"after").unwrap();
    assert_eq!(
        outputs(&m),
        [vec![3, 42, 44], vec![1, 71], vec![1, 71, 0, 0, 0]]
    );
    vec![a, b, inspect]
}
#[test]
fn mutable_group_retries_b_alone_through_reopen() {
    let memory = rollback(MemoryStore::new_mutable_publication(), |s| s);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ab.db");
    let sql = rollback(sqlite(&path), |s| {
        drop(s);
        reopen(&path)
    });
    assert_eq!(memory, sql);
    header(&path, (1, 1, 5), &[(0, 0), (0, 1), (0, 2), (1, 4)]);
}

fn header(path: &Path, expected: (u64, u64, u64), rows: &[(u64, u64)]) {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let h = c
        .query_row(
            "SELECT generation,entry_count,next_ordinal FROM mutable_map_header",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(expected, h);
    let mut q = c
        .prepare("SELECT generation,ordinal FROM mutable_map_row ORDER BY generation,ordinal")
        .unwrap();
    let actual = q
        .query_map([], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, u64>(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(actual, rows);
    let totals = c
        .query_row(
            "SELECT retained_rows,retained_bytes FROM mutable_map_control WHERE id=1",
            [],
            |r| Ok((r.get::<_, u64>(0)?, r.get::<_, u64>(1)?)),
        )
        .unwrap();
    assert_eq!(totals, (rows.len() as u64, 65 * rows.len() as u64));
}

#[test]
fn mutable_point_edits_survive_sparse_gaps_and_header_only_clear() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edits.db");
    let mut m = create(sqlite(&path));
    m.deliver(1, "A", FUEL).unwrap();
    m.publish([1; 16], b"A").unwrap();
    m.deliver(2, "inspect", FUEL).unwrap();
    m.publish([2; 16], b"same session").unwrap();
    assert_eq!(outputs(&m), [vec![3, 42, 44], vec![3, 0, 1, 1, 1]]);
    drop(m);
    header(&path, (0, 3, 4), &[(0, 1), (0, 2), (0, 3)]);
    let mut m = resume(reopen(&path));
    m.deliver(3, "reinsert", FUEL).unwrap();
    m.publish([3; 16], b"insert").unwrap();
    drop(m);
    let rows = [(0, 1), (0, 2), (0, 3), (0, 4)];
    header(&path, (0, 4, 5), &rows);
    for i in [4, 5] {
        let mut m = resume(reopen(&path));
        m.deliver(i, "clear", FUEL).unwrap();
        m.publish([i as u8; 16], b"clear").unwrap();
        let counts = m.into_store().trial_read_counts();
        assert_eq!(counts.entry_update_attempts, 0);
        assert_eq!(counts.header_update_attempts, u64::from(i == 4));
        assert_eq!((counts.rows, counts.order_reads), (0, 0));
        header(&path, (1, 0, 5), &rows);
    }
    let mut m = resume(reopen(&path));
    m.deliver(6, "inspect", FUEL).unwrap();
    m.publish([6; 16], b"empty").unwrap();
    assert_eq!(outputs(&m).last().unwrap(), &[0, 0, 0, 0, 0]);
    m.deliver(7, "reinsert", FUEL).unwrap();
    m.publish([7; 16], b"fresh").unwrap();
    drop(m);
    header(&path, (1, 1, 6), &[(0, 1), (0, 2), (0, 3), (0, 4), (1, 5)]);
}

#[test]
fn mutable_primitive_keys_jobs_and_unsupported_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("primitive.db");
    let mut m = create(sqlite(&path));
    m.deliver(1, "numeric", FUEL).unwrap();
    for name in [
        "unsupported",
        "reference",
        "iterator",
        "spread",
        "loop",
        "each",
    ] {
        assert!(
            matches!(m.deliver(2, name, FUEL), Err(Error::Rejected(_))),
            "{name}"
        );
        assert_eq!(m.usage().inputs, 1);
    }
    assert!(matches!(
        m.deliver(2, "over", FUEL),
        Err(Error::Quota { .. })
    ));
    m.publish([1; 16], b"numeric").unwrap();
    drop(m);
    let mut m = resume(reopen(&path));
    m.deliver(2, "numeric_read", FUEL).unwrap();
    m.publish([2; 16], b"verify").unwrap();
    assert_eq!(outputs(&m), [vec![5, 62, 1, 1], vec![5, 62, 1, 1]]);
    // Enumerating an own property does not iterate the indexed Map data.
    m.deliver(3, "own", FUEL).unwrap();
    m.publish([3; 16], b"own").unwrap();
    drop(m);
    let mut m = resume(reopen(&path));
    m.deliver(4, "read_own", FUEL).unwrap();
    m.publish([4; 16], b"read").unwrap();
    assert_eq!(&outputs(&m)[2..], &[vec![9], vec![9, 22]]);
}

#[test]
fn mutable_matched_entries_charge_logical_differences() {
    let mut m = create(MemoryStore::new_mutable_publication());
    let mut one = |i: u64, name: &str| {
        let r = m.deliver(i, name, FUEL).unwrap();
        m.publish([i as u8; 16], b"price").unwrap();
        r.raw
    };
    let insert = one(1, "set9");
    let replacement = one(2, "set9");
    let hit = one(3, "delete9");
    let miss = one(4, "delete9");
    let clear = one(5, "clear");
    let empty = one(6, "clear");
    assert_eq!(insert, replacement + 16_404);
    assert_eq!(hit, miss + 16_384);
    assert_eq!(clear, empty + 24);
}

#[cfg(feature = "publication-test-hooks")]
#[test]
fn mutable_writer_failure_reply_loss_and_process_exit() {
    use ironhorse_snapshot::{publication::Reconciliation, StoreError};
    use ironhorse_store_sqlite::set_publication_test_hook;
    use std::process::Command;
    const PATH: &str = "IH_M4P2_FAULT_DB";
    const MODE: &str = "IH_M4P2_FAULT_MODE";
    fn inject(committed: bool) -> Result<(), StoreError> {
        match (std::env::var(MODE).unwrap().as_str(), committed) {
            ("exit-before", false) | ("exit-after", true) => std::process::exit(73),
            ("fail", false) | ("lost", true) => Err(StoreError::Io("writer fault".into())),
            _ => Ok(()),
        }
    }
    fn stage(m: &mut DeliveryMachine<SqliteHeapStore>) {
        m.deliver(1, "A", FUEL).unwrap();
        m.deliver(2, "B", FUEL).unwrap();
    }
    if let Some(path) = std::env::var_os(PATH) {
        let mut m = resume(reopen(path.as_ref()));
        let before = m.committed().unwrap();
        stage(&mut m);
        set_publication_test_hook(inject);
        let outcome = m.publish([1; 16], b"A+B");
        match std::env::var(MODE).unwrap().as_str() {
            "fail" => {
                assert!(matches!(outcome, Err(Error::Store(StoreError::Io(_)))));
                assert_eq!(m.committed().unwrap(), before);
                assert_eq!(m.usage().inputs, 0);
            }
            "lost" => {
                assert!(matches!(outcome, Err(Error::Unresolved)));
                assert!(matches!(
                    m.deliver(3, "inspect", FUEL),
                    Err(Error::Unresolved)
                ));
                assert_eq!(m.reconcile(true).unwrap(), Reconciliation::Committed);
                assert_eq!(outputs(&m), [vec![3, 42, 44], vec![1, 71]]);
            }
            _ => panic!("missed transaction hook"),
        }
        return;
    }
    for mode in ["fail", "lost", "exit-before", "exit-after"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fault.db");
        let before = create(sqlite(&path)).committed().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "mutable_writer_failure_reply_loss_and_process_exit",
            ])
            .env(PATH, &path)
            .env(MODE, mode)
            .output()
            .unwrap();
        assert_eq!(
            status.status.code(),
            Some(if mode.starts_with("exit") { 73 } else { 0 }),
            "{mode} {} {}",
            String::from_utf8_lossy(&status.stdout),
            String::from_utf8_lossy(&status.stderr)
        );
        if matches!(mode, "fail" | "exit-before") {
            header(&path, (0, 3, 3), &[(0, 0), (0, 1), (0, 2)]);
            let mut m = resume(reopen(&path));
            assert_eq!(m.committed().unwrap(), before);
            stage(&mut m);
            m.publish([2; 16], b"A+B").unwrap();
        }
        header(&path, (1, 1, 5), &[(0, 0), (0, 1), (0, 2), (1, 4)]);
        let mut m = resume(reopen(&path));
        let saved = m.committed().unwrap();
        assert_eq!(saved.frontier, 2);
        assert_eq!(saved.transaction, b"A+B");
        assert_eq!(saved.pending.len(), 1);
        assert_eq!(Some(saved.pending[0].proof.clone()), saved.last_proof);
        assert_eq!(outputs(&m), [vec![3, 42, 44], vec![1, 71]]);
        m.deliver(3, "inspect", FUEL).unwrap();
        m.publish([3; 16], b"after").unwrap();
        assert_eq!(outputs(&m).last().unwrap(), &[1, 71, 0, 0, 0]);
    }
}

// Set.prototype.isSubsetOf calls the captured native Map.has once for
// each Set entry without dispatching one bytecode per lookup.
#[test]
fn mutable_native_loop_replay_reserves_selected_reads() {
    fn check<S: HeapStore + 'static>(store: S, program: Program) -> (DeliveryReceipt, u128, u128) {
        let mut m =
            DeliveryMachine::create_indexed(store, program, Limits::default(), b"").unwrap();
        let receipt = m.deliver(1, "has", FUEL).unwrap();
        let reserve = m.usage().recovery_reserve;
        assert!(matches!(m.deliver(2, "bad", FUEL), Err(Error::Rejected(_))));
        assert_eq!(m.usage().replay_executions, 1);
        let dispatched = m.usage().replay_dispatches;
        m.publish([1; 16], b"accepted").unwrap();
        assert_eq!(outputs(&m), [vec![1, 7]]);
        (receipt, reserve, dispatched)
    }
    let mut results = vec![];
    for n in [10, 1000] {
        let seed = format!(
            "globalThis.m = new Map(); globalThis.s = new Set();
            for (let i=0; i<{n}; ++i) {{ m.set(i,i); s.add(i); }}"
        );
        let program = || {
            Program::compile_mutable(
                &[
                    ("has", "emit(new Uint8Array([s.isSubsetOf(m),m.get(7)]));"),
                    ("bad", "m.set({},0);"),
                ],
                7,
                &seed,
            )
            .unwrap()
        };
        let resident = check(MemoryStore::new_mutable_publication(), program());
        let dir = tempfile::tempdir().unwrap();
        let sql = SqliteHeapStore::create_mutable_publication(
            dir.path().join("set.db"),
            program().profile(),
        )
        .unwrap();
        assert_eq!(check(sql, program()), resident);
        results.push(resident);
    }
    assert_eq!(results[1].2, results[0].2);
    assert!(results[1].1 >= results[0].1 + 990 * 512);
}
