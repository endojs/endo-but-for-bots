//! Black-box delivery and durability controls, with an independent guest packet.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

mod checks {
    include!("ironhorse_delivery/checks.rs");
    include!("ironhorse_delivery/q1_replay.rs");
}

use checks::{Harness, ResultOfInput, State};
use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::{HeapStore, MemoryStore, StoreError};
use ironhorse_store_sqlite::SqliteHeapStore;

const LARGE: u64 = 1_000_000_000;

fn program() -> Program {
    let mut entries = checks::scripts();
    entries.extend_from_slice(checks::Q1_REPLAY_SCRIPTS);
    entries.extend([
        ("m3:emit", "emit(new Uint8Array([41]));"),
        (
            "m3:count",
            "globalThis.count = (globalThis.count || 0) + 1; emit(new Uint8Array([count]));",
        ),
        ("m3:none", "0;"),
        ("m3:throw", "throw 7;"),
        ("m3:over", "emit(new Uint8Array([1,2,3,4]));"),
        ("m3:loop", "for (;;) {}"),
        ("m3:nested", "globalThis.n = 10; (function (cb) {globalThis.n++; cb();})(function () {emit(new Uint8Array([n]));});"),
        ("m3:quota", "try { globalThis.n = 99; emit(new Uint8Array([99])); emit(new Uint8Array([1, 2, 3])); } catch (_) { globalThis.n = 98; } finally { globalThis.n = 97; }"),
        ("m3:read", "emit(new Uint8Array([n]));"),
        ("m3:next", "globalThis.n++; emit(new Uint8Array([n]));"),
        ("m3:winner", "globalThis.n = 70; emit(new Uint8Array([n]));"),
    ]);
    Program::compile(&entries, 7).expect("strict entries")
}

struct Fixture<S: HeapStore> {
    machine: Option<DeliveryMachine<S>>,
    next: u128,
    reattach: Box<dyn Fn(S) -> DeliveryMachine<S>>,
    inputs: Vec<(u64, String, u64, ResultOfInput)>,
}

impl<S: HeapStore> Fixture<S> {
    fn new(store: S, reopen_store: impl Fn(S) -> S + 'static) -> Self {
        let machine = DeliveryMachine::create(store, program(), Limits::default(), b"").unwrap();
        Self {
            machine: Some(machine),
            next: 1,
            reattach: Box::new(move |store| {
                DeliveryMachine::resume(reopen_store(store), program(), Limits::default()).unwrap()
            }),
            inputs: Vec::new(),
        }
    }

    fn vm(&mut self) -> &mut DeliveryMachine<S> {
        self.machine.as_mut().unwrap()
    }
}

impl<S: HeapStore> Harness for Fixture<S> {
    fn input(&mut self, ordinal: u64, name: &str, fuel: u64) -> ResultOfInput {
        let result = match self.vm().deliver(ordinal, name, fuel) {
            Ok(r) => ResultOfInput::Staged {
                raw: r.raw,
                whole: r.whole,
                remaining: r.remaining,
            },
            Err(Error::Fuel { .. }) => ResultOfInput::Fuel,
            Err(Error::Quota { .. } | Error::Capacity(_)) => ResultOfInput::Quota,
            Err(Error::Rejected(_)) => ResultOfInput::Rejected,
            Err(e) => panic!("unexpected {name} failure: {e:?}"),
        };
        self.inputs
            .push((ordinal, name.to_owned(), fuel, result.clone()));
        result
    }
    fn publish(&mut self, transaction: &[u8]) {
        let id = self.next.to_be_bytes();
        self.next += 1;
        self.vm().publish(id, transaction).unwrap();
    }
    fn abort(&mut self) {
        self.vm().abort().unwrap();
    }
    fn reopen(&mut self) {
        let before = self.vm().committed().unwrap();
        let store = self.machine.take().unwrap().into_store();
        let restored = (self.reattach)(store);
        assert_eq!(restored.committed().unwrap(), before);
        self.machine = Some(restored);
    }
    fn state(&mut self) -> State {
        let snap = self.vm().committed().unwrap();
        let mut pending = vec![];
        for batch in snap.pending {
            for (i, e) in batch.effects.into_iter().enumerate() {
                pending.push((
                    format!("{:?}/{i}", batch.proof.committed.heap.0),
                    e.tag,
                    e.bytes,
                ));
            }
        }
        State {
            frontier: snap.metadata.frontier,
            transaction: snap.metadata.transaction,
            pending,
        }
    }
}

macro_rules! paired {
    ($name:ident) => {{
        let mut memory = Fixture::new(MemoryStore::new(), |store| store);
        checks::$name(&mut memory);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.db");
        let db = SqliteHeapStore::open_publication(&path, program().profile()).unwrap();
        let mut sqlite = Fixture::new(db, move |store| {
            store.close().unwrap();
            SqliteHeapStore::open_publication(&path, program().profile()).unwrap()
        });
        checks::$name(&mut sqlite);
        assert_eq!(sqlite.inputs, memory.inputs);
    }};
}
#[test]
fn prefix_rollback() {
    paired!(prefix_rollback);
}
#[test]
fn jobs_and_effects() {
    paired!(jobs_and_effects);
}

#[test]
fn q1_unpublished_replay() {
    paired!(q1_unpublished_replay);
}

fn fresh(limits: Limits) -> DeliveryMachine<MemoryStore> {
    DeliveryMachine::create(MemoryStore::new(), program(), limits, b"initial").unwrap()
}

#[test]
fn accounting_and_identity() {
    use ironhorse_vm::{delivery_copy_debit, DeliveryQuota};
    for (len, price) in [(0, 16), (1, 16408), (8, 131096), (9, 147488)] {
        assert_eq!(delivery_copy_debit(len), Some(price));
    }
    assert_eq!(delivery_copy_debit(u64::MAX), None);
    assert!(Program::compile(&[("dup", "1;"), ("dup", "2;")], 7).is_err());
    assert!(Program::compile(&[("sloppy", "with ({}) {}")], 7).is_err());
    let one = Program::compile(&[("a", "1;")], 7).unwrap().profile();
    for (name, body, tag) in [("b", "1;", 7), ("a", "2;", 7), ("a", "1;", 8)] {
        assert_ne!(
            one,
            Program::compile(&[(name, body)], tag).unwrap().profile()
        );
    }
    let mut m = fresh(Limits::default());
    // BEGIN_STRICT and INTEGER cost two dispatches in addition to the
    // three invocation dispatches. THROW escapes with its half-credit
    // replacement. There is no EVAL_ENVIRONMENT in strict Script.
    let (code, _) =
        ironhorse_compile::compile_atoms_goal("throw 7;", ironhorse_compile::Goal::Script, true)
            .unwrap();
    assert_eq!(
        ironhorse_vm::disassemble(&code),
        [
            (0, "begin_strict"),
            (2, "integer"),
            (4, "throw"),
            (5, "return")
        ]
    );
    const THROW_RAW: u64 = 5 * 65_536 + 17_688 + 32_768;
    let thrown = m.deliver(1, "m3:throw", THROW_RAW >> 16).unwrap();
    assert_eq!((thrown.raw, thrown.remaining), (THROW_RAW, 0));
    m.abort().unwrap();
    assert!(matches!(
        m.deliver(1, "m3:throw", (THROW_RAW >> 16) - 1),
        Err(Error::Fuel {
            attempted_raw: Some(THROW_RAW),
            remaining: 0,
            ..
        })
    ));
    let original = m.committed().unwrap();
    assert!(matches!(
        m.deliver(1, "m3:none", 1 << 48),
        Err(Error::Rejected(_))
    ));
    assert!(matches!(
        m.deliver(2, "m3:none", LARGE),
        Err(Error::Rejected(_))
    ));
    assert_eq!(m.committed().unwrap(), original);
    let r = m.deliver(1, "m3:nested", (1 << 48) - 1).unwrap();
    assert_eq!(r.whole, r.raw >> 16);
    assert!(r.whole > 0);
    m.abort().unwrap();
    assert!(matches!(m.deliver(1,"m3:nested",r.whole-1),
        Err(Error::Fuel { attempted_whole:Some(v), remaining:0, .. }) if v >= r.whole));
    let exact = m.deliver(1, "m3:nested", r.whole).unwrap();
    assert_eq!((exact.raw, exact.remaining), (r.raw, 0));
    m.publish([1; 16], b"cursor 1").unwrap();
    assert_eq!(m.committed().unwrap().pending[0].effects[0].bytes, [11]);
    let mut m = DeliveryMachine::resume(m.into_store(), program(), Limits::default()).unwrap();
    let before = m.committed().unwrap();
    assert!(matches!(
        m.deliver(2, "m3:loop", 100),
        Err(Error::Fuel { .. })
    ));
    assert_eq!(m.committed().unwrap(), before);
    m.deliver(2, "m3:none", LARGE).unwrap();
    m.publish([2; 16], b"no outputs").unwrap();
    let state = m.committed().unwrap();
    assert_eq!(state.last_proof.unwrap().id, [2; 16]);
    assert_eq!(state.frontier, 2);
    assert_eq!(state.pending, before.pending);
    assert!(DeliveryMachine::resume(
        m.into_store(),
        program(),
        Limits {
            max_output_bytes: 1,
            ..Limits::default()
        }
    )
    .is_err());

    let mut m = fresh(Limits {
        max_output_bytes: 3,
        ..Limits::default()
    });
    m.deliver(1, "m3:nested", LARGE).unwrap();
    assert!(matches!(
        m.deliver(2, "m3:quota", LARGE),
        Err(Error::Quota {
            resource: DeliveryQuota::OutputBytes,
            limit: 2,
            ..
        })
    ));
    assert_eq!(m.usage().replay_executions, 1);
    m.deliver(2, "m3:read", LARGE).unwrap();
    m.publish([3; 16], b"two").unwrap();
    let outputs = &m.committed().unwrap().pending[0].effects;
    assert_eq!(outputs.len(), 2);
    assert!(outputs.iter().all(|e| e.tag == 7 && e.bytes == [11]));
}

#[test]
fn recovery_capacity() {
    let mut probe = fresh(Limits::default());
    let a = probe.deliver(1, "m3:emit", LARGE).unwrap();
    for entry in ["prefix_a", "prefix_b"] {
        let mut m = fresh(Limits::default());
        m.deliver(1, "seed", LARGE).unwrap();
        m.publish([1; 16], b"seed").unwrap();
        if entry == "prefix_b" {
            m.deliver(2, "prefix_a", LARGE).unwrap();
            m.publish([2; 16], b"prefix").unwrap();
        }
        let next = m.committed().unwrap().frontier + 1;
        let r = m.deliver(next, entry, LARGE).unwrap();
        let expected = m.usage().recovery_reserve;
        for times in 1..=3 {
            assert!(matches!(
                m.deliver(next + 1, "m3:loop", 20),
                Err(Error::Fuel { .. })
            ));
            let u = m.usage();
            assert_eq!(u.replay_executions, times);
            assert_eq!(u.recovery_spent, u128::from(times) * expected);
            assert_eq!(u.replay_raw, u128::from(times) * u128::from(r.raw));
            assert!(u.replay_gross_raw >= u.replay_raw);
            assert!(u.replay_dispatches > 0);
        }
        eprintln!("M3 prefix={entry} usage={:?}", m.usage());
        m.abort().unwrap();
    }
    let reserve = probe.usage().recovery_reserve;
    let journal = probe.usage().journal_bytes;
    for delta in [-1i32, 0, 1] {
        let mut m = fresh(Limits {
            max_recovery_work: reserve.checked_add_signed(i128::from(delta)).unwrap(),
            ..Limits::default()
        });
        let attempt = m.deliver(1, "m3:emit", LARGE);
        if delta < 0 {
            assert!(matches!(
                attempt,
                Err(Error::Capacity("extended recovery work"))
            ));
            assert_eq!(m.usage().inputs, 0);
            assert_eq!(m.usage().recovery_attempts, 1);
            continue;
        }
        assert_eq!(attempt.unwrap(), a);
        assert!(matches!(
            m.deliver(2, "m3:loop", 20),
            Err(Error::Fuel { .. })
        ));
        let usage = m.usage();
        assert_eq!(usage.recovery_spent, reserve);
        assert_eq!(usage.replay_executions, 1);
        assert_eq!(usage.replay_raw, u128::from(a.raw));
        assert!(matches!(
            m.deliver(2, "m3:none", 0),
            Err(Error::Capacity("recovery work"))
        ));
        assert_eq!(m.usage().recovery_attempts, 1);
        m.publish([4; 16], b"one").unwrap();
        assert_eq!(m.committed().unwrap().frontier, 1);
    }
    let mut m = fresh(Limits {
        max_recovery_work: reserve,
        ..Limits::default()
    });
    m.deliver(1, "m3:emit", LARGE).unwrap();
    assert!(matches!(
        m.deliver(2, "m3:none", LARGE),
        Err(Error::Capacity("extended recovery work"))
    ));
    assert_eq!(m.usage().inputs, 1);
    m.abort().unwrap();
    assert_eq!(m.committed().unwrap().frontier, 0);
    for limits in [
        Limits {
            max_inputs: 1,
            ..Limits::default()
        },
        Limits {
            max_journal_bytes: journal,
            ..Limits::default()
        },
        Limits {
            max_output_records: 1,
            ..Limits::default()
        },
        Limits {
            max_output_bytes: 1,
            ..Limits::default()
        },
    ] {
        let mut m = fresh(limits);
        m.deliver(1, "m3:emit", LARGE).unwrap();
        assert!(matches!(
            m.deliver(2, "m3:emit", LARGE),
            Err(Error::Capacity(_) | Error::Quota { .. })
        ));
        assert_eq!((m.usage().inputs, m.usage().output_bytes), (1, 1));
        m.publish([5; 16], b"one").unwrap();
        assert_eq!(m.committed().unwrap().pending[0].effects.len(), 1);
    }
}

fn sqlite(path: &std::path::Path) -> SqliteHeapStore {
    SqliteHeapStore::open_publication(path, program().profile()).unwrap()
}

fn reopen(path: &std::path::Path) -> DeliveryMachine<SqliteHeapStore> {
    DeliveryMachine::resume(sqlite(path), program(), Limits::default()).unwrap()
}

fn seed(path: &std::path::Path) {
    let mut m = DeliveryMachine::create(sqlite(path), program(), Limits::default(), b"").unwrap();
    m.deliver(1, "seed", LARGE).unwrap();
    m.publish([1; 16], b"seed").unwrap();
}

#[test]
fn crash_recovery() {
    use std::process::Command;
    if let Some(path) = std::env::var_os("IH_M3_CRASH_FIXTURE") {
        let mut m = reopen(path.as_ref());
        m.deliver(2, "prefix_a", LARGE).unwrap();
        m.deliver(3, "prefix_b", LARGE).unwrap();
        if std::env::var_os("IH_M3_AFTER").is_some() {
            m.publish([2; 16], b"committed").unwrap();
        }
        // No Drop and no acknowledgement to the parent.
        std::process::exit(73);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.db");
    seed(&path);
    let original = reopen(&path).committed().unwrap();
    for after in [false, true] {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "crash_recovery"])
            .env("IH_M3_CRASH_FIXTURE", &path)
            .env_remove("IH_M3_AFTER");
        if after {
            child.env("IH_M3_AFTER", "1");
        }
        assert_eq!(child.output().unwrap().status.code(), Some(73));
        let m = reopen(&path);
        let state = m.committed().unwrap();
        if !after {
            assert_eq!(state, original);
            continue;
        }
        assert_eq!(state.frontier, 3);
        assert_eq!(state.transaction, b"committed");
        assert_eq!(state.last_proof.unwrap().id, [2; 16]);
        assert_eq!(state.pending.len(), 1);
        assert_eq!(
            state.pending[0]
                .effects
                .iter()
                .map(|e| e.bytes.clone())
                .collect::<Vec<_>>(),
            [vec![41], vec![42]]
        );
    }
    let mut stale = reopen(&path);
    stale.deliver(4, "m3:next", LARGE).unwrap();
    let mut displaced = reopen(&path);
    displaced.deliver(4, "m3:next", LARGE).unwrap();
    let mut winner = reopen(&path);
    winner.deliver(4, "m3:winner", LARGE).unwrap();
    winner.publish([3; 16], b"winner").unwrap();
    let authoritative = winner.committed().unwrap();
    assert!(matches!(
        displaced.deliver(5, "m3:loop", 20),
        Err(Error::Store(StoreError::BaselineMismatch { .. }))
    ));
    let rejected = displaced.last_failed_recovery().unwrap();
    assert_eq!(rejected.recovery_attempts, 1);
    assert!(rejected.recovery_spent > 0);
    assert_eq!(rejected.replay_executions, 0);
    assert_eq!(rejected.inputs, 1);
    assert_eq!(displaced.usage().inputs, 0);
    assert_eq!(displaced.usage().output_records, 0);
    assert_eq!(displaced.usage().recovery_spent, 0);
    assert!(matches!(
        displaced.publish([5; 16], b"invalidated"),
        Err(Error::Rejected("empty group"))
    ));
    assert_eq!(displaced.committed().unwrap(), authoritative);
    assert!(matches!(
        stale.publish([4; 16], b"stale"),
        Err(Error::Store(_))
    ));
    assert_eq!(stale.committed().unwrap(), authoritative);
    assert_eq!(authoritative.pending[1].effects[0].bytes, [70]);

    displaced
        .deliver(authoritative.frontier + 1, "m3:next", LARGE)
        .unwrap();
    assert_eq!(displaced.committed().unwrap(), authoritative);
    displaced.publish([6; 16], b"explicit next").unwrap();
    let next = displaced.committed().unwrap();
    assert_eq!(next.frontier, authoritative.frontier + 1);
    assert_eq!(next.pending.len(), authoritative.pending.len() + 1);
    assert_eq!(
        next.pending[..authoritative.pending.len()],
        authoritative.pending
    );
    let effects = &next.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].bytes, [71]);
}

#[test]
fn disposition() {
    use ironhorse_snapshot::publication::PendingBatch;
    use rusqlite::{params, Connection};
    use std::process::Command;
    fn send(receiver: &Connection, batch: &PendingBatch, index: usize) {
        let (heap, position) = batch.occurrence_id(index).unwrap();
        let value = &batch.effects[index];
        assert_eq!(value.tag, 7);
        let tx = receiver.unchecked_transaction().unwrap();
        tx.execute("INSERT INTO sends VALUES (?1)", params![value.bytes])
            .unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO accepted VALUES (?1, ?2, ?3)",
            params![heap.0.as_slice(), position, value.bytes],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    if let Some(path) = std::env::var_os("IH_M3_RECEIVER_FIXTURE") {
        let path = std::path::Path::new(&path);
        let mut m = reopen(path);
        m.deliver(2, "prefix_a", LARGE).unwrap();
        m.deliver(3, "prefix_b", LARGE).unwrap();
        m.publish([2; 16], b"first").unwrap();
        let receiver = Connection::open(path.with_extension("receiver")).unwrap();
        send(&receiver, &m.committed().unwrap().pending[0], 0);
        std::process::exit(74);
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("machine.db");
    seed(&path);
    let receiver = Connection::open(path.with_extension("receiver")).unwrap();
    receiver
        .execute_batch(
            "CREATE TABLE sends(payload BLOB);
        CREATE TABLE accepted(heap BLOB, position INTEGER, payload BLOB, UNIQUE(heap,position));",
        )
        .unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "disposition"])
        .env("IH_M3_RECEIVER_FIXTURE", &path)
        .output()
        .unwrap();
    assert_eq!(
        child.status.code(),
        Some(74),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    let trace = |sql| {
        receiver
            .prepare(sql)
            .unwrap()
            .query_map([], |row| row.get::<_, Vec<u8>>(0))
            .unwrap()
            .map(|bytes| bytes.unwrap()[0])
            .collect::<Vec<_>>()
    };
    assert_eq!(trace("SELECT payload FROM accepted ORDER BY rowid"), [41]);
    let first = reopen(&path).committed().unwrap().pending.remove(0);
    let mut m = reopen(&path);
    assert_eq!(m.committed().unwrap().pending, [first.clone()]);
    m.deliver(4, "m3:next", LARGE).unwrap();
    m.publish([3; 16], b"second").unwrap();
    drop(m);
    let mut m = reopen(&path);
    let pending = m.committed().unwrap().pending;
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0], first);
    send(&receiver, &pending[0], 0);
    send(&receiver, &pending[0], 1);
    send(&receiver, &pending[1], 0);
    assert_eq!(
        trace("SELECT payload FROM sends ORDER BY rowid"),
        [41, 41, 42, 43]
    );
    assert_eq!(
        trace("SELECT payload FROM accepted ORDER BY rowid"),
        [41, 42, 43]
    );
    m.dispose(first.proof.committed, b"ack one").unwrap();
    drop(m);
    let mut m = reopen(&path);
    assert_eq!(m.committed().unwrap().pending, pending[1..]);
    m.dispose(pending[1].proof.committed, b"ack two").unwrap();
    let state = m.committed().unwrap();
    assert_eq!(state.frontier, 4);
    assert!(state.pending.is_empty());
    assert_eq!(state.transaction, b"ack two");
    m.deliver(5, "m3:emit", LARGE).unwrap();
    m.publish([4; 16], b"new").unwrap();
    let new = m.committed().unwrap().pending.remove(0);
    send(&receiver, &new, 0);
    assert_eq!(
        trace("SELECT payload FROM accepted ORDER BY rowid"),
        [41, 42, 43, 41]
    );
}

#[test]
fn interruptions_discard_the_group() {
    use ironhorse_vm::DeliveryControl;
    use std::sync::{atomic::AtomicBool, Arc};
    use std::time::{Duration, Instant};
    let mut m = fresh(Limits::default());
    let seed = m.committed().unwrap();
    for cancel in [false, true] {
        m.deliver(1, "m3:emit", LARGE).unwrap();
        let control = if cancel {
            DeliveryControl {
                cancellation: Some(Arc::new(AtomicBool::new(true))),
                ..DeliveryControl::default()
            }
        } else {
            DeliveryControl {
                deadline: Some(Instant::now() + Duration::from_millis(5)),
                ..DeliveryControl::default()
            }
        };
        let result = m.deliver_controlled(2, "m3:loop", LARGE, control);
        assert!(matches!(
            (cancel, result),
            (true, Err(Error::Cancelled)) | (false, Err(Error::TimedOut))
        ));
        assert_eq!(m.usage().inputs, 0);
        assert_eq!(m.committed().unwrap(), seed);
        assert!(matches!(
            m.publish([1; 16], b"unreachable"),
            Err(Error::Rejected(_))
        ));
    }
}

// An independent failure boundary around the existing verified memory store.
// A lost response can precede or follow the actual store operation.
mod faults {
    use ironhorse_snapshot::publication::{
        PublicationCommit, PublicationHead, PublicationProfile, PublicationSnapshot,
    };
    use ironhorse_snapshot::store::{
        CommitVerifier, HeapStore, MemoryStore, StoreError, StoreManifest,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Clone, Copy)]
    pub enum Fault {
        Before,
        After,
        Unavailable,
        Known,
        None,
    }

    pub struct Store(pub MemoryStore, pub Rc<Cell<Fault>>);
    impl HeapStore for Store {
        fn is_publication_store(&self) -> Result<bool, StoreError> {
            self.0.is_publication_store()
        }
        fn manifest(&self) -> Result<StoreManifest, StoreError> {
            self.0.manifest()
        }
        fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
            self.0.read_small_state()
        }
        fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
            self.0.read_slot_page(page)
        }
        fn read_chunk_extent(&self, ext: u32) -> Result<Vec<u8>, StoreError> {
            self.0.read_chunk_extent(ext)
        }
        fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
            self.0.inventory()
        }
        fn read_free_seg(&self, seg: u32) -> Result<Vec<u8>, StoreError> {
            self.0.read_free_seg(seg)
        }
        fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
            self.0.page_edges()
        }
        fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
            self.0.commit_verified(verify)
        }
        fn read_publication(
            &self,
            profile: PublicationProfile,
        ) -> Result<PublicationSnapshot, StoreError> {
            if matches!(self.1.get(), Fault::Unavailable) {
                return Err(StoreError::Io("offline".into()));
            }
            self.0.read_publication(profile)
        }
        fn commit_publication_verified(
            &mut self,
            op: &PublicationCommit<'_>,
            verify: &mut CommitVerifier<'_>,
        ) -> Result<(), StoreError> {
            match self.1.get() {
                Fault::Known => return Err(StoreError::Io("known rollback".into())),
                Fault::Before => return Err(StoreError::PublicationUncertain("lost".into())),
                _ => {}
            }
            self.0.commit_publication_verified(op, verify)?;
            if matches!(self.1.get(), Fault::After) {
                return Err(StoreError::PublicationUncertain("lost".into()));
            }
            Ok(())
        }
        fn dispose_publication(
            &mut self,
            profile: PublicationProfile,
            expected: PublicationHead,
            batch: PublicationHead,
            data: &[u8],
        ) -> Result<(), StoreError> {
            self.0.dispose_publication(profile, expected, batch, data)?;
            if matches!(self.1.get(), Fault::After) {
                return Err(StoreError::PublicationUncertain("lost".into()));
            }
            Ok(())
        }
    }
}

#[test]
fn ambiguous_submission() {
    use faults::{Fault, Store};
    use ironhorse_snapshot::publication::Reconciliation;
    use std::cell::Cell;
    use std::rc::Rc;
    for fault in [Fault::Before, Fault::After, Fault::Known] {
        let control = Rc::new(Cell::new(Fault::None));
        let mut m = DeliveryMachine::create(
            Store(MemoryStore::new(), control.clone()),
            program(),
            Limits::default(),
            b"initial",
        )
        .unwrap();
        let seed = m.committed().unwrap();
        m.deliver(1, "m3:count", LARGE).unwrap();
        control.set(fault);
        let result = m.publish([1; 16], b"transaction");
        if matches!(fault, Fault::Known) {
            assert!(matches!(result, Err(Error::Store(_))));
            assert_eq!(m.committed().unwrap(), seed);
        } else {
            assert!(matches!(result, Err(Error::Unresolved)));
            control.set(Fault::Unavailable);
            assert!(matches!(m.reconcile(true), Err(Error::Store(_))));
            assert!(matches!(m.committed(), Err(Error::Unresolved)));
            assert!(matches!(
                m.publish([2; 16], b"second"),
                Err(Error::Unresolved)
            ));
            assert!(matches!(
                m.deliver(1, "m3:count", LARGE),
                Err(Error::Unresolved)
            ));
            assert!(matches!(
                m.dispose(seed.head, b"ack"),
                Err(Error::Unresolved)
            ));
            assert!(matches!(m.abort(), Err(Error::Unresolved)));
            control.set(Fault::None);
            if matches!(fault, Fault::Before) {
                assert_eq!(m.reconcile(false).unwrap(), Reconciliation::Unresolved);
                assert_eq!(m.reconcile(true).unwrap(), Reconciliation::Absent);
                assert_eq!(m.committed().unwrap(), seed);
            } else {
                assert_eq!(m.reconcile(true).unwrap(), Reconciliation::Committed);
            }
        }
        if !matches!(fault, Fault::After) {
            control.set(Fault::None);
            m.deliver(1, "m3:count", LARGE).unwrap();
            m.publish([2; 16], b"transaction").unwrap();
        }
        let state = m.committed().unwrap();
        assert_eq!(state.frontier, 1);
        assert_eq!(state.pending.len(), 1);
        assert_eq!(state.pending[0].effects[0].bytes, [1]);
        control.set(Fault::After);
        assert!(matches!(
            m.dispose(state.head, b"accepted"),
            Err(Error::Unresolved)
        ));
        assert_eq!(m.reconcile(true).unwrap(), Reconciliation::Committed);
        assert!(m.committed().unwrap().pending.is_empty());
        m.deliver(2, "m3:none", LARGE).unwrap();
        assert!(matches!(
            m.publish([3; 16], b"no outputs"),
            Err(Error::Unresolved)
        ));
        assert_eq!(m.reconcile(true).unwrap(), Reconciliation::Committed);
        let no_outputs = m.committed().unwrap();
        assert_eq!(no_outputs.last_proof.unwrap().id, [3; 16]);
        assert_eq!(no_outputs.frontier, 2);
        assert!(no_outputs.pending.is_empty());
    }
}

fn harden_prefix_program(size: usize) -> Program {
    let base = if size == 8 { 4096 } else { 0 };
    let setup = format!(
        "globalThis.buf = new ArrayBuffer(104857600);
        globalThis.view = new Uint8Array(buf, {base}, {size});
        view[0] = 17; view[view.length - 1] = 29;
        view.graph = {{ marker: 31 }};
        globalThis.alias = new Uint8Array(buf, {base}, 1);
        globalThis.originalView = view;
        globalThis.originalGraph = view.graph;"
    );
    Program::compile(
        &[
            ("seed", setup.as_str()),
            ("a", "globalThis.n = 41; emit(new Uint8Array([n]));"),
            (
                "b",
                "if (!Object.isExtensible(view)) emit(new Uint8Array([201]));
                if (harden(view) === view) emit(new Uint8Array([++globalThis.n]));",
            ),
            (
                "probe",
                "alias[0] = 18;
                emit(new Uint8Array([n, view[0], view[view.length - 1], view.graph.marker,
                    Object.isExtensible(view) ? 1 : 0, Object.isFrozen(view.graph) ? 1 : 0,
                    originalView === view ? 1 : 0, originalGraph === view.graph ? 1 : 0,
                    alias.buffer === view.buffer && view.buffer === buf ? 1 : 0]));",
            ),
        ],
        7,
    )
    .unwrap()
}

fn harden_prefix_store(path: &std::path::Path, program: &Program) -> SqliteHeapStore {
    SqliteHeapStore::open_publication(path, program.profile()).unwrap()
}

fn harden_prefix_seed(path: &std::path::Path, size: usize) -> DeliveryMachine<SqliteHeapStore> {
    let program = harden_prefix_program(size);
    let store = harden_prefix_store(path, &program);
    let mut machine = DeliveryMachine::create(store, program, Limits::default(), b"").unwrap();
    machine.deliver(1, "seed", LARGE).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine
}

fn harden_prefix_reopen(path: &std::path::Path, size: usize) -> DeliveryMachine<SqliteHeapStore> {
    let program = harden_prefix_program(size);
    let store = harden_prefix_store(path, &program);
    DeliveryMachine::resume(store, program, Limits::default()).unwrap()
}

fn harden_prefix_receipt(receipt: ironhorse_vm::DeliveryReceipt) -> [u64; 3] {
    [receipt.raw, receipt.whole, receipt.remaining]
}

fn assert_harden_prefix_outbox(machine: &DeliveryMachine<SqliteHeapStore>, expected: &[&[&[u8]]]) {
    let pending = machine.committed().unwrap().pending;
    assert_eq!(pending.len(), expected.len());
    for (batch, bytes) in pending.iter().zip(expected) {
        assert_eq!(batch.effects.len(), bytes.len());
        for (effect, bytes) in batch.effects.iter().zip(*bytes) {
            assert_eq!(effect.tag, 7);
            assert_eq!(&effect.bytes, bytes);
        }
    }
}

fn harden_prefix_retry(
    machine: &mut DeliveryMachine<SqliteHeapStore>,
    exact: u64,
) -> Vec<[u64; 3]> {
    let seed = machine.committed().unwrap();
    assert_eq!(seed.frontier, 1);
    assert_eq!(seed.transaction, b"seed");
    assert!(seed.pending.is_empty());
    let a = machine.deliver(2, "a", LARGE).unwrap();
    let short = machine.deliver(3, "b", exact - 1);
    let Err(Error::Fuel {
        attempted_raw: Some(attempted_raw),
        attempted_whole: Some(attempted_whole),
        last_settled_raw,
        remaining: 0,
    }) = short
    else {
        panic!("expected one-short refusal, got {short:?}");
    };
    assert!(attempted_whole >= exact);
    assert!(last_settled_raw < attempted_raw);
    assert_eq!(machine.committed().unwrap(), seed);
    let usage = machine.usage();
    assert_eq!(
        (usage.inputs, usage.output_records, usage.output_bytes),
        (1, 1, 1)
    );
    assert_eq!((usage.recovery_attempts, usage.replay_executions), (1, 1));
    assert_eq!(usage.replay_raw, u128::from(a.raw));
    let b = machine.deliver(3, "b", exact).unwrap();
    assert_eq!((b.whole, b.remaining), (exact, 0));
    assert_eq!(machine.committed().unwrap(), seed);
    machine.publish([2; 16], b"retry").unwrap();
    let successor = machine.committed().unwrap();
    assert_eq!(successor.frontier, 3);
    assert_eq!(successor.last_proof.unwrap().expected, seed.head);
    assert_harden_prefix_outbox(machine, &[&[&[41], &[42]]]);
    vec![
        harden_prefix_receipt(a),
        [attempted_raw, attempted_whole, last_settled_raw],
        harden_prefix_receipt(b),
    ]
}

fn harden_prefix_observe(path: &std::path::Path, size: usize) -> [u64; 3] {
    let mut machine = harden_prefix_reopen(path, size);
    let before = machine.committed().unwrap();
    assert_eq!(before.frontier, 3);
    assert_eq!(before.transaction, b"retry");
    assert_harden_prefix_outbox(&machine, &[&[&[41], &[42]]]);
    let probe = machine.deliver(4, "probe", LARGE).unwrap();
    machine.publish([3; 16], b"read").unwrap();
    let after = machine.committed().unwrap();
    assert_eq!(after.frontier, 4);
    assert_eq!(after.pending[0], before.pending[0]);
    assert_harden_prefix_outbox(
        &machine,
        &[&[&[41], &[42]], &[&[42, 18, 29, 31, 0, 1, 1, 1, 1]]],
    );
    harden_prefix_receipt(probe)
}

#[test]
fn harden_with_prefix() {
    use std::{env, path::Path, process::Command};

    const PATH: &str = "IH_M3_HARDEN_PATH";
    const SIZE: &str = "IH_M3_HARDEN_SIZE";
    const ACTION: &str = "IH_M3_HARDEN_ACTION";
    const EXACT: &str = "IH_M3_HARDEN_EXACT";
    const SEED_HEAP: &str = "IH_M3_HARDEN_SEED_HEAP";
    const RECEIPTS: &str = "harden-receipts=";

    if let Some(path) = env::var_os(PATH) {
        let path = Path::new(&path);
        let size = env::var(SIZE).unwrap().parse().unwrap();
        let receipts = match env::var(ACTION).unwrap().as_str() {
            "retry" => {
                let mut machine = harden_prefix_reopen(path, size);
                assert_eq!(
                    hex::encode(machine.committed().unwrap().head.heap.0),
                    env::var(SEED_HEAP).unwrap()
                );
                let exact = env::var(EXACT).unwrap().parse().unwrap();
                let receipts = harden_prefix_retry(&mut machine, exact);
                machine.into_store().close().unwrap();
                receipts
            }
            "observe" => vec![harden_prefix_observe(path, size)],
            action => panic!("unknown harden-prefix action: {action}"),
        };
        println!("{RECEIPTS}{}", serde_json::to_string(&receipts).unwrap());
        return;
    }
    for size in [104_857_600, 8] {
        let dir = tempfile::tempdir().unwrap();
        let warm_path = dir.path().join("warm.sqlite");
        let cold_path = dir.path().join("cold.sqlite");
        let mut warm = harden_prefix_seed(&warm_path, size);
        let seed = warm.committed().unwrap();
        // Copy the committed SQLite snapshot, including WAL-visible data,
        // while keeping the original machine live for the warm control.
        rusqlite::Connection::open(&warm_path)
            .unwrap()
            .execute("VACUUM INTO ?1", [cold_path.to_str().unwrap()])
            .unwrap();
        let a = warm.deliver(2, "a", LARGE).unwrap();
        let b = warm.deliver(3, "b", LARGE).unwrap();
        warm.abort().unwrap();
        assert_eq!(warm.committed().unwrap(), seed);
        let warm_retry = harden_prefix_retry(&mut warm, b.whole);
        assert_eq!(warm_retry[0], harden_prefix_receipt(a));
        assert_eq!(warm_retry[2], [b.raw, b.whole, 0]);
        warm.into_store().close().unwrap();
        let warm_probe = harden_prefix_observe(&warm_path, size);

        let child = |action| -> Vec<[u64; 3]> {
            let output = Command::new(env::current_exe().unwrap())
                .args(["--exact", "harden_with_prefix", "--nocapture"])
                .env(PATH, &cold_path)
                .env(SIZE, size.to_string())
                .env(ACTION, action)
                .env(EXACT, b.whole.to_string())
                .env(SEED_HEAP, hex::encode(seed.head.heap.0))
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success(),
                "harden_with_prefix view={size} {action}: {}\n{stdout}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr),
            );
            let json = stdout
                .lines()
                .find_map(|line| line.strip_prefix(RECEIPTS))
                .expect("child receipt");
            serde_json::from_str(json).unwrap()
        };
        assert_eq!(child("retry"), warm_retry);
        assert_eq!(child("observe"), [warm_probe]);
        eprintln!(
            "harden_with_prefix view={size} raw={} whole={} retry={warm_retry:?} probe={warm_probe:?}",
            b.raw, b.whole
        );
    }
}

#[path = "ironhorse_delivery/cursor.rs"]
mod cursor;
#[path = "../../engine/targets/native/fixtures/native-map-cursor/checks.rs"]
mod cursor_checks;
#[path = "ironhorse_delivery/indexed.rs"]
mod indexed;
#[path = "../../engine/targets/native/fixtures/native-indexed-publication/checks.rs"]
mod indexed_checks;
#[path = "ironhorse_delivery/indexed_reconcile.rs"]
mod indexed_reconcile;

#[path = "ironhorse_delivery/reference.rs"]
mod reference;
#[path = "../../engine/targets/native/fixtures/native-map-reference/checks.rs"]
mod reference_checks;
