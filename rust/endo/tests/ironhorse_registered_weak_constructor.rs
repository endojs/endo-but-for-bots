//! SQLite publication and replay of native registered-symbol completions.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::store::StoreError;
use ironhorse_store_sqlite::SqliteHeapStore;
use std::path::Path;

const FUEL: u64 = 1_000_000;
const SCRIPTS: &[(&str, &str)] = &[
    (
        "seed",
        r#"
            void Array.prototype[Symbol.iterator];
            void [].values().next;
            globalThis.weakKey = Symbol.for('persisted-weak-key');
            globalThis.weakTrace = 0;
        "#,
    ),
    (
        "invalid",
        r#"
            try {
                new WeakMap([[weakKey, 1]]);
                weakTrace = 9;
            } catch (error) {
                weakTrace = error instanceof TypeError ? 1 : 8;
            } finally {
                weakTrace = 10 * weakTrace + 2;
            }
            weakTrace = 10 * weakTrace + 3;
            emit(new Uint8Array([weakTrace]));
        "#,
    ),
    ("read", "emit(new Uint8Array([weakTrace]));"),
];

fn program() -> Program {
    Program::compile_combined_lookup(SCRIPTS, 7).unwrap()
}

fn create(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = program();
    let store = SqliteHeapStore::open_publication(path, program.profile()).unwrap();
    DeliveryMachine::create(store, program, Limits::default(), b"").unwrap()
}

fn attach(path: &Path) -> Result<DeliveryMachine<SqliteHeapStore>, Error> {
    let program = program();
    let store = SqliteHeapStore::open_publication(path, program.profile())?;
    DeliveryMachine::resume(store, program, Limits::default())
}

fn seed(path: &Path) {
    let mut machine = create(path);
    machine.deliver(1, "seed", FUEL).unwrap();
    machine.publish([1; 16], b"registered symbol").unwrap();
}

fn replay_and_reopen(path: &Path) {
    let mut machine = attach(path).unwrap();
    let seeded = machine.committed().unwrap();
    let receipt = machine.deliver(2, "invalid", FUEL).unwrap();
    assert!(matches!(
        machine.deliver(3, "read", 0),
        Err(Error::Fuel { .. })
    ));
    assert_eq!(machine.usage().replay_executions, 1);
    assert_eq!(machine.usage().replay_raw, u128::from(receipt.raw));
    assert_eq!(machine.committed().unwrap(), seeded);
    machine.publish([2; 16], b"caught TypeError").unwrap();
    let published = machine.committed().unwrap();
    assert_eq!(published.frontier, 2);
    let effects = &published.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].tag, 7);
    assert_eq!(effects[0].bytes, [123]);
    drop(machine);

    let mut machine = attach(path).unwrap();
    assert_eq!(machine.committed().unwrap(), published);
    machine.deliver(3, "read", FUEL).unwrap();
    machine.publish([3; 16], b"cold read").unwrap();
    let cold = machine.committed().unwrap();
    let effects = &cold.pending.last().unwrap().effects;
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].bytes, [123]);
}

#[test]
fn persisted_registered_symbol_throws_after_reopen_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("registered-weak.sqlite");
    seed(&path);
    replay_and_reopen(&path);
}

// Run this same trusted fixture in separate builds of the pinned historical reader and candidate.
#[test]
#[ignore = "requires separate historical and candidate binaries and a disposable SQLite path"]
fn paired_reader() {
    let path = std::env::var_os("IH_WEAK_HISTORY").expect("IH_WEAK_HISTORY");
    let path = Path::new(&path);
    match std::env::var("IH_WEAK_READER_ACTION").as_deref() {
        Ok("historical") => {
            seed(path);
            let mut machine = attach(path).unwrap();
            let before = machine.committed().unwrap();
            assert_eq!(before.frontier, 1);
            assert!(matches!(
                machine.deliver(2, "invalid", FUEL),
                Err(Error::Engine("native delivery failed"))
            ));
            drop(machine);
            assert_eq!(attach(path).unwrap().committed().unwrap(), before);
        }
        Ok("candidate") => {
            seed(path);
            replay_and_reopen(path);
        }
        Ok("crossed") => {
            let before = std::fs::read(path).unwrap();
            assert!(matches!(
                attach(path),
                Err(Error::Store(StoreError::Unsupported(
                    "incompatible native publication profile"
                )))
            ));
            assert_eq!(std::fs::read(path).unwrap(), before);
        }
        other => panic!("expected historical, candidate or crossed: {other:?}"),
    }
}
