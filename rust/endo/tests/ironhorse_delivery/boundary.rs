use super::*;
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const PATH_VAR: &str = "IH_M3_TRANSACTION_DB";
const AFTER: &str = "IH_M3_TRANSACTION_AFTER";
const DISPOSE: &str = "IH_M3_TRANSACTION_DISPOSE";

struct Writer(Child);
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn suspend(committed: bool) -> Result<(), ironhorse_snapshot::store::StoreError> {
    if committed == std::env::var_os(AFTER).is_some() {
        let path = std::env::var_os(PATH_VAR).unwrap();
        std::fs::write(Path::new(&path).with_extension("ready"), b"ready").unwrap();
        // Bound the lifetime even if the parent disappears.
        std::thread::sleep(Duration::from_secs(60));
        panic!("transaction child outlived the parent");
    }
    Ok(())
}

fn reopen(path: &Path) -> DeliveryMachine<SqliteHeapStore> {
    let program = program();
    let store = SqliteHeapStore::open_publication(path, program.profile()).unwrap();
    DeliveryMachine::resume(store, program, Limits::default()).unwrap()
}

fn stage(m: &mut DeliveryMachine<SqliteHeapStore>) {
    m.deliver(2, "a", FUEL).unwrap();
    m.deliver(3, "next", FUEL).unwrap();
}

fn raw_state(path: &Path) -> Vec<(String, Vec<u8>)> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut stmt = db
        .prepare("SELECT key,value FROM meta ORDER BY key")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

pub(super) fn exercise() {
    if let Some(path) = std::env::var_os(PATH_VAR) {
        let mut m = reopen(path.as_ref());
        let disposing = std::env::var_os(DISPOSE).is_some();
        if !disposing {
            stage(&mut m);
        }
        let batch = m.committed().unwrap().head;
        ironhorse_store_sqlite::set_publication_test_hook(suspend);
        if disposing {
            m.dispose(batch, b"sent").unwrap();
        } else {
            m.publish([2; 16], b"committed").unwrap();
        }
        panic!("missed transaction boundary");
    }
    for disposing in [false, true] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("recovery.db");
            drop(seed(&path, Rc::new(Capture::default())));
            if disposing {
                let mut m = reopen(&path);
                stage(&mut m);
                m.publish([2; 16], b"committed").unwrap();
            }
            let before = reopen(&path).committed().unwrap();
            let original = raw_state(&path);
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "consumer_transaction_crash"])
                .stdout(std::process::Stdio::null())
                .env(PATH_VAR, &path)
                .env_remove(AFTER)
                .env_remove(DISPOSE);
            if after {
                cmd.env(AFTER, "1");
            }
            if disposing {
                cmd.env(DISPOSE, "1");
            }
            let mut writer = Writer(cmd.spawn().unwrap());
            let start = Instant::now();
            while !path.with_extension("ready").exists() {
                assert!(writer.0.try_wait().unwrap().is_none());
                assert!(start.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(10));
            }
            let observed = raw_state(&path);
            assert_eq!(observed != original, after);
            writer.0.kill().unwrap();
            assert!(!writer.0.wait().unwrap().success());
            assert_eq!(raw_state(&path), observed);

            let mut m = reopen(&path);
            let state = m.committed().unwrap();
            if !after {
                assert_eq!(state, before);
                if disposing {
                    m.dispose(before.head, b"sent").unwrap();
                } else {
                    stage(&mut m);
                    m.publish([3; 16], b"committed").unwrap();
                }
            }
            let state = m.committed().unwrap();
            assert_eq!(state.frontier, 3);
            assert_eq!(
                state.last_proof.as_ref().unwrap().id,
                if after || disposing { [2; 16] } else { [3; 16] }
            );
            if disposing {
                assert_eq!(state.transaction, b"sent");
                assert!(state.pending.is_empty());
                assert!(state.last_disposition.is_some());
            } else {
                assert_eq!(state.transaction, b"committed");
                assert_eq!(state.pending.len(), 1);
                assert_eq!(
                    state.pending[0]
                        .effects
                        .iter()
                        .map(|e| (e.tag, e.bytes.clone()))
                        .collect::<Vec<_>>(),
                    [(7, vec![41]), (7, vec![42])]
                );
            }
            m.deliver(4, "next", FUEL).unwrap();
            m.publish([4; 16], b"resumed").unwrap();
            let resumed = m.committed().unwrap();
            assert_eq!(resumed.frontier, 4);
            assert_eq!(resumed.pending.len(), if disposing { 1 } else { 2 });
            assert_eq!(resumed.pending.last().unwrap().effects[0].bytes, [43]);
        }
    }
}
