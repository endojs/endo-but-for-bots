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
        Change, MemoryStore, NextHead, Output, PointKey, Publication, Space, Store, StoreError,
        StoreErrorKind, StoreGroup, OBJECT_REST_SPREAD_FORMAT,
    },
    vm::{
        create_object_rest_spread_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};
use rusqlite::{params, Connection, OpenFlags};

const FIRST: &str = "releaseFirst(2); out(5);";
const ACCEPT: &str = "releaseSecond(3); out(9);";
const REJECT: &str = "rejectSecond(23); out(9);";
const BUDGET: u64 = 100_000;
const SLOT: &[u8] = b"script-async-object-literal/";
const OWNER: &[u8] = b"script-object-literal-owner/";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-object-literal-restart-{}-{}",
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
        self.0.join("literal.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn provision(store: &impl Store, extra: usize) -> FuelAccounting {
    let setup = format!(
        "
        function out(x) {{ emit(new Uint8Array([x])); }}
        let releaseFirst, releaseSecond, rejectSecond;
        let first = new Promise(function(resolve) {{ releaseFirst = resolve; }});
        let second = new Promise(function(resolve, reject) {{
            releaseSecond = resolve; rejectSecond = reject;
        }});
        let source = {{keep: 13}};
        let prototype = {{lookup: 20}};
        Object.defineProperty(source, 'probe', {{
            enumerable: true, get: function() {{ out(1); return source; }}
        }});
        for (let index = 0; index < {extra}; index = index + 1) {{ source[index] = 7; }}
        async function task() {{
            try {{
                let final = {{__proto__: prototype, ...source,
                    nested: {{...{{marker: 4}}, a: await first, b: await second}}
                }};
                out(final.keep + final.lookup + final.nested.a + final.nested.b);
                out(final.probe === source ? 8 : 99);
            }} catch (error) {{
                out(error);
            }}
        }}
        task();
        "
    );
    let mut group = store.begin(None).unwrap();
    create_object_rest_spread_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    create_object_rest_spread_compartment(&mut group, 2, &[]).unwrap();
    for source in [&setup, FIRST, ACCEPT, REJECT] {
        let artifact =
            compile_artifact_for_profile(source, ScriptProfile::ObjectRestSpread).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::ObjectRestSpread).unwrap();
    }
    publish(group, &setup, "first-await")
}

fn publish(mut group: impl StoreGroup, source: &str, revision: &str) -> FuelAccounting {
    let fuel = deliver(&mut group, source);
    commit(group, revision);
    fuel
}

fn deliver(group: &mut impl StoreGroup, source: &str) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, source, BUDGET).unwrap()
    else {
        panic!("delivery did not become quiescent")
    };
    fuel
}

fn commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: OBJECT_REST_SPREAD_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_),
    ));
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

struct Observed<G> {
    inner: G,
    targets: Vec<[u8; 8]>,
    ownership_reads: Vec<(u8, usize)>,
    ownership_deletes: Vec<u8>,
    new_owner_reads: usize,
    new_ownership_writes: Vec<u8>,
}

impl<G> Observed<G> {
    fn new(inner: G, slots: &[(Vec<u8>, Vec<u8>)]) -> Self {
        Self {
            inner,
            targets: slots
                .iter()
                .map(|(_, slot)| slot[8..].try_into().unwrap())
                .collect(),
            ownership_reads: vec![],
            ownership_deletes: vec![],
            new_owner_reads: 0,
            new_ownership_writes: vec![],
        }
    }

    fn observe(&mut self, key: &PointKey, width: usize) {
        if key.space == Space::Execution {
            if key.key.starts_with(SLOT) && self.ownership_deletes.is_empty() {
                self.ownership_reads.push((0, width));
            }
            if key.key.starts_with(OWNER) {
                if self.ownership_deletes.is_empty() {
                    self.ownership_reads.push((1, width));
                } else {
                    self.new_owner_reads += 1;
                }
            }
        }
        if key.space == Space::Heap
            && self.ownership_deletes.is_empty()
            && self
                .targets
                .iter()
                .any(|target| key.key.get(1..9) == Some(target))
        {
            // The fixed object-kind and extensibility points are permitted.
            assert!(
                matches!(key.key.as_slice(), [1 | 9, ..]) && key.key.len() == 9,
                "target property read before ownership consumption: {key:?}"
            );
        }
    }
}

impl<G: StoreGroup> StoreGroup for Observed<G> {
    fn checkpoint_format(&self) -> &str {
        self.inner.checkpoint_format()
    }

    fn fail_group(&mut self) {
        self.inner.fail_group();
    }
    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.inner.stage_group(changes)
    }
    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.begin_delivery()
    }
    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        for change in changes {
            let (key, changes) = match change {
                Change::Delete(key) => (key, &mut self.ownership_deletes),
                Change::Put(key, _) => (key, &mut self.new_ownership_writes),
            };
            if key.key.starts_with(SLOT) {
                changes.push(0);
            }
            if key.key.starts_with(OWNER) {
                changes.push(1);
            }
        }
        self.inner.stage(changes, outputs)
    }
    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        for key in keys {
            self.observe(key, usize::MAX);
        }
        self.inner.read(keys)
    }
    fn read_bounded(
        &mut self,
        key: &PointKey,
        width: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.observe(key, width);
        self.inner.read_bounded(key, width)
    }
    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.finish_delivery()
    }
    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.inner.discard_delivery()
    }
    fn discard(self) -> Result<(), StoreError> {
        self.inner.discard()
    }
    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        self.inner.commit(next, retire)
    }
}

#[test]
fn object_literal_restart_reads_fixed_metadata_and_reuses_targets() {
    let mut outcomes = Vec::new();
    for (extra, finish, expected) in [
        (0, ACCEPT, &[9, 38, 8][..]),
        (128, ACCEPT, &[9, 38, 8]),
        (128, REJECT, &[9, 23]),
    ] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let warm = MemoryStore::new();
        {
            let cold = SqliteStore::open(&path).unwrap();
            assert_eq!(provision(&cold, extra), provision(&warm, extra));
            assert_eq!(outputs(&cold, "first-await"), [1]);
        }
        let first = points(&path, SLOT);
        assert_eq!(first.len(), 2);
        assert_eq!(points(&path, OWNER).len(), 2);
        let frame = points(&path, b"script-async-frame/");
        assert_eq!(frame.len(), 1);
        assert_eq!(frame[0].1.len(), 129);
        assert_eq!(&frame[0].1[121..], &[0, 0, 0, 0, 0, 0, 0, 2]);

        let first_fuel = publish(
            warm.begin(Some("first-await")).unwrap(),
            FIRST,
            "second-await",
        );
        {
            let cold = SqliteStore::open(&path).unwrap();
            let mut observed = Observed::new(cold.begin(Some("first-await")).unwrap(), &first);
            assert_eq!(deliver(&mut observed, FIRST), first_fuel);
            assert_eq!(
                observed.ownership_reads,
                [(0, 16), (1, 12), (0, 16), (1, 12)]
            );
            assert_eq!(observed.ownership_deletes, [0, 1, 0, 1]);
            assert_eq!(observed.new_owner_reads, 2);
            assert_eq!(observed.new_ownership_writes, [0, 1, 0, 1]);
            commit(observed, "second-await");
            assert_eq!(outputs(&cold, "second-await"), [5]);
        }
        let second = points(&path, SLOT);
        assert_eq!(second.len(), 2);
        for ((old_key, old_slot), (new_key, new_slot)) in first.iter().zip(&second) {
            assert_ne!(old_key, new_key);
            assert_eq!(old_slot, new_slot);
        }

        let second_fuel = publish(
            warm.begin(Some("second-await")).unwrap(),
            finish,
            "finished",
        );
        {
            let cold = SqliteStore::open(&path).unwrap();
            let mut observed = Observed::new(cold.begin(Some("second-await")).unwrap(), &second);
            assert_eq!(deliver(&mut observed, finish), second_fuel);
            assert_eq!(
                observed.ownership_reads,
                [(0, 16), (1, 12), (0, 16), (1, 12)]
            );
            assert_eq!(observed.ownership_deletes, [0, 1, 0, 1]);
            commit(observed, "finished");
            assert_eq!(outputs(&cold, "finished"), expected);
        }
        assert!(points(&path, SLOT).is_empty());
        assert!(points(&path, OWNER).is_empty());
        outcomes.push((first_fuel, second_fuel));
    }
    assert_eq!(outcomes[0], outcomes[1]);
    assert_eq!(outcomes[1].0, outcomes[2].0);
}

#[test]
fn resume_rejects_single_point_substitution_with_another_compartment_global() {
    for (mutation, diagnostic) in [
        ("operand", "invalid continuation object literal slot"),
        ("slot", "invalid continuation object literal slot"),
        ("owner", "invalid continuation object literal owner"),
        (
            "count",
            "continuation dimensions do not match verified Await",
        ),
    ] {
        let fixture = Fixture::new();
        let path = fixture.path();
        let pending = {
            let store = SqliteStore::open(&path).unwrap();
            provision(&store, 0);
            store.snapshot().unwrap().unwrap()
        };
        let slots = points(&path, SLOT);
        let (slot_key, old_slot) = &slots[1];
        let operand = u32::from_be_bytes(old_slot[4..8].try_into().unwrap());
        let continuation = &slot_key[SLOT.len()..][..8];
        let compartments = points(&path, b"script-global/");
        let (global_key, global) = &compartments[1];
        assert!(global_key.ends_with(&2u64.to_be_bytes()));
        assert_eq!(global.len(), 8);
        let target = &old_slot[8..];
        assert_ne!(target, global);
        let (key, value) = match mutation {
            "operand" => (
                [
                    b"script-async-value/".as_slice(),
                    continuation,
                    &(2 + operand).to_be_bytes(),
                ]
                .concat(),
                [&[6u8][..], global].concat(),
            ),
            "slot" => (slot_key.clone(), [&old_slot[..8], global].concat()),
            "owner" => (
                [OWNER, target].concat(),
                [continuation, &0u32.to_be_bytes()].concat(),
            ),
            "count" => {
                let (key, mut frame) = points(&path, b"script-async-frame/").pop().unwrap();
                frame[125..].copy_from_slice(&1u32.to_be_bytes());
                (key, frame)
            }
            _ => unreachable!(),
        };
        {
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=?1 WHERE key=?2",
                    params![value, key]
                )
                .unwrap(),
                1
            );
        }
        let store = SqliteStore::open(&path).unwrap();
        let mut group = Observed::new(store.begin(Some("first-await")).unwrap(), &slots);
        let error = run_delivery(&mut group, 1, FIRST, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(error.diagnostic, diagnostic);
        assert!(group.ownership_deletes.is_empty());
        if mutation == "count" {
            assert!(group.ownership_reads.is_empty());
        }
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), pending);
        assert!(store.batch(&pending, "second-await").unwrap().is_none());
    }
}

#[test]
fn ownership_debits_stop_before_reads_and_roll_back_atomic_writes() {
    let fixture = Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    provision(&store, 0);
    let head = store.snapshot().unwrap().unwrap();
    let slots = points(&path, SLOT);
    let owners = points(&path, OWNER);
    let full_fuel = {
        let mut group = store.begin(Some("first-await")).unwrap();
        let fuel = deliver(&mut group, FIRST);
        group.discard().unwrap();
        fuel.consumed
    };
    let try_budget = |budget| {
        let mut group = Observed::new(store.begin(Some("first-await")).unwrap(), &slots);
        assert!(matches!(
            run_delivery(&mut group, 1, FIRST, budget).unwrap(),
            DeliveryProgress::FuelExhausted { fuel } if fuel.consumed == budget
        ));
        let observations = (
            group.ownership_reads.len(),
            group.ownership_deletes.len(),
            group.new_owner_reads,
            group.new_ownership_writes.len(),
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap(), head);
        assert!(store.batch(&head, "second-await").unwrap().is_none());
        observations
    };

    let (mut low, mut high) = (0, full_fuel - 1);
    while high - low > 1 {
        let mid = (high + low) / 2;
        if try_budget(mid).0 == 0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    // Two roles, each with a forward read, backlink read and a fixed kind
    // check. The four subsequent deletion debits buy one atomic write.
    for (offset, reads) in [1, 2, 2, 3, 4, 4, 4, 4, 4].into_iter().enumerate() {
        assert_eq!(try_budget(high + offset as u64), (reads, 0, 0, 0));
    }

    let (mut low, mut high) = (high + 8, full_fuel);
    while high - low > 1 {
        let mid = (high + low) / 2;
        if try_budget(mid).2 == 0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    // Each recapture pays before the backlink absence read and both writes.
    for (offset, owner_reads) in [1, 1, 1, 2, 2].into_iter().enumerate() {
        assert_eq!(try_budget(high + offset as u64), (4, 4, owner_reads, 0));
    }
    assert_eq!(points(&path, SLOT), slots);
    assert_eq!(points(&path, OWNER), owners);
}
