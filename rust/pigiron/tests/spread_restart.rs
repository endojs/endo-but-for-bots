#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind, StoreGroup,
        SPREAD_FORMAT,
    },
    vm::{create_spread_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};
use rusqlite::{params, Connection, OpenFlags};

const SETUP: &str = "
    function out(x) { emit(new Uint8Array([x])); }
    let releaseFirst, releaseSecond, rejectSecond;
    let first = new Promise(function(resolve) { releaseFirst = resolve; });
    let second = new Promise(function(resolve, reject) {
        releaseSecond = resolve;
        rejectSecond = reject;
    });
    let owner = {base: 6};
    let original = owner;
    owner.method = function(a, b, c) {
        out(this === original ? 8 : 99);
        return this.base + a + b + c;
    };
    async function task() {
        try {
            let result = 1 + owner.method(...[1], [...[2], await first, ...await second][2], 4);
            out(result);
        } catch (error) {
            out(error);
        }
    }
    task();
";
const FIRST: &str = "
    owner.method = function() { out(99); };
    owner = {};
    releaseFirst(3);
    out(5);
";
const ACCEPT: &str = "releaseSecond([7]); out(9);";
const REJECT: &str = "rejectSecond(23); out(9);";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-spread-restart-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.0.join("spread.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn provision(store: &impl Store) -> FuelAccounting {
    let mut group = store.begin(None).unwrap();
    create_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    for source in [SETUP, FIRST, ACCEPT, REJECT] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::IterableSpread).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::IterableSpread).unwrap();
    }
    publish(group, SETUP, "first-await")
}

fn publish(mut group: impl StoreGroup, source: &str, revision: &str) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(&mut group, 1, source, 10_000).unwrap()
    else {
        panic!("delivery {revision} did not become quiescent")
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: SPREAD_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_),
    ));
    fuel
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap()
        .iter()
        .map(|record| {
            assert_eq!(record.tag, 7);
            let [byte] = record.payload.as_slice() else {
                panic!("expected one output byte")
            };
            *byte
        })
        .collect()
}

fn points(path: &Path, prefix: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut query = db
        .prepare("SELECT key,value FROM pigiron_record WHERE substr(key,1,?)=? ORDER BY key")
        .unwrap();
    query
        .query_map(params![prefix.len(), prefix], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn spread_restart_transfers_builder_identity_and_preserves_guest_effects_and_fuel() {
    for (finish, expected) in [(ACCEPT, &[9, 8, 19][..]), (REJECT, &[9, 23][..])] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let warm = MemoryStore::new();
        assert_eq!(
            provision(&SqliteStore::open(&path).unwrap()),
            provision(&warm)
        );

        let first = points(&path, b"script-spread-builder/");
        assert_eq!(first.len(), 2);
        let first_frames = points(&path, b"script-async-spread/");
        assert_eq!(first_frames.len(), 2);
        let frame = points(&path, b"script-async-frame/");
        assert_eq!(frame.len(), 1);
        assert_eq!(frame[0].1.len(), 125);
        assert_eq!(&frame[0].1[121..125], &2u32.to_be_bytes());

        let warm_fuel = publish(
            warm.begin(Some("first-await")).unwrap(),
            FIRST,
            "second-await",
        );
        {
            let cold = SqliteStore::open(&path).unwrap();
            assert_eq!(
                publish(
                    cold.begin(Some("first-await")).unwrap(),
                    FIRST,
                    "second-await"
                ),
                warm_fuel
            );
            assert_eq!(outputs(&cold, "second-await"), [5]);
        }
        let second = points(&path, b"script-spread-builder/");
        let second_frames = points(&path, b"script-async-spread/");
        assert_eq!(second.len(), 2);
        assert_eq!(second_frames.len(), 2);
        for ((first_key, first_record), (second_key, second_record)) in
            first.into_iter().zip(second)
        {
            assert_eq!(first_key, second_key);
            assert_eq!(&first_record[..6], &second_record[..6]);
            assert_ne!(&first_record[6..14], &second_record[6..14]);
        }
        for ((first_key, first_slot), (second_key, second_slot)) in
            first_frames.into_iter().zip(second_frames)
        {
            assert_ne!(first_key, second_key);
            assert_eq!(first_slot, second_slot);
        }

        let warm_fuel = publish(
            warm.begin(Some("second-await")).unwrap(),
            finish,
            "finished",
        );
        {
            let cold = SqliteStore::open(&path).unwrap();
            assert_eq!(
                publish(
                    cold.begin(Some("second-await")).unwrap(),
                    finish,
                    "finished"
                ),
                warm_fuel
            );
            assert_eq!(outputs(&cold, "finished"), expected);
            assert_eq!(outputs(&cold, "finished"), outputs(&warm, "finished"));
            let mut group = cold.begin(Some("finished")).unwrap();
            let counter = PointKey {
                space: Space::Allocation,
                key: b"script-spread".to_vec(),
            };
            assert_eq!(
                group.read(&[counter]).unwrap(),
                vec![Some(2u64.to_be_bytes().to_vec())]
            );
        }
        assert!(points(&path, b"script-spread-").is_empty());
        assert!(points(&path, b"script-async-spread/").is_empty());
    }
}

#[test]
fn spread_restart_rejects_tampered_await_path_and_aliased_slots() {
    for alias in [false, true] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let pending = {
            let store = SqliteStore::open(&path).unwrap();
            provision(&store);
            store.snapshot().unwrap().unwrap()
        };
        let frames = points(&path, b"script-async-spread/");
        let (key, mut slot) = frames[1].clone();
        if alias {
            slot[4..].copy_from_slice(&frames[0].1[4..]);
        } else {
            slot[0] ^= 1;
        }
        {
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=?1 WHERE key=?2",
                    params![slot, key]
                )
                .unwrap(),
                1
            );
        }
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("first-await")).unwrap();
        let error = run_delivery(&mut group, 1, FIRST, 10_000).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(error.diagnostic, "invalid continuation spread slot");
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), pending);
        assert!(store.batch(&pending, "second-await").unwrap().is_none());
    }
}
