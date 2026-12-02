//! Dynamic Symbol keys keep only the existing property and Map point links.
#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, Store, StoreErrorKind, StoreGroup},
    vm::{create_guest_symbols_compartment, run_delivery, DeliveryProgress, Endowment},
};

const BUDGET: u64 = 100_000;
const BUILD: &str = "
    const saved = (function () {
        const a = Symbol('species'), b = Symbol('species'), r = Symbol.for('species');
        const object = {
            s: 0,
            [a]: 1,
            [Symbol.species]: 2,
            [b]: 3,
            get [r]() { return 4; },
            set [r](v) { this.last = v; }
        };
        const map = new Map();
        map.set(a, 10);
        map.set(b, 11);
        map.set(r, 12);
        map.set(Symbol.species, 13);
        map.set(a, 14);
        const retired = new Map();
        retired.set(a, 16);
        retired.clear();
        retired.set(b, 17);
        const iter = map.keys();
        iter.next();
        return {object, map, iter, retired};
    })();
    const solo = {[Symbol('sole')]: 99};
";
const USE: &str = "
    const object = saved.object;
    const keys = Object.getOwnPropertySymbols(object);
    const a = keys[0], r = keys[3];
    const b = saved.iter.next().value;
    const rebuilt = {...object};
    const d = Object.getOwnPropertyDescriptor(object, r);
    object[r] = 8;
    const names = Object.getOwnPropertyNames({x: 7, [a]: 2});
    const array = [];
    array[a] = 91;
    const child = {};
    const root = {[a]: child};
    harden(root);
    const seen = [];
    for (let k in object) seen.push(k);
    emit(new Uint8Array([
        a !== b && a !== r && b === keys[2] && keys[1] === Symbol.species && r === Symbol.for('species'),
        saved.map.size === 4 && saved.map.get(a) === 14 && saved.map.get(b) === 11
            && saved.map.has(r) && saved.map.get(Symbol.species) === 13
            && !saved.retired.has(a) && saved.retired.get(b) === 17,
        rebuilt[a] === 1 && rebuilt[b] === 3 && rebuilt[r] === 4 && rebuilt[Symbol.species] === 2,
        d.get.name === 'get [species]' && d.set.name === 'set [species]' && object.last === 8,
        names.length === 1 && names[0] === 'x' && array.length === 0 && array[a] === 91,
        Object.isFrozen(child) && seen.length === 2 && seen[0] === 's' && seen[1] === 'last',
        delete object[a] && delete object[b] && saved.map.delete(a) && !saved.map.has(a)
    ]));
    object[a] = 100;
    emit(new Uint8Array([Object.getOwnPropertySymbols(object)[2] === a]));
";
const NAMES: &str = "emit(new Uint8Array([Object.getOwnPropertyNames(solo).length]));";
const SYMBOLS: &str = "emit(new Uint8Array([Object.getOwnPropertySymbols(solo).length]));";
const SUSPEND: &str = "
    let release;
    const gate = new Promise(function (resolve) {release = resolve;});
    const own = Object.getOwnPropertySymbols(saved.object);
    async function literal() {
        const result = {[own[0]]: await gate};
        emit(new Uint8Array([Object.getOwnPropertySymbols(result)[0] === own[0]]));
    }
    async function rest() {
        const {[own[0]]: excluded, [await gate]: other, ...remaining} = saved.object;
        emit(new Uint8Array([excluded === 1 && other === 2 && !(own[0] in remaining)
            && !(Symbol.species in remaining) && remaining[own[2]] === 3]));
    }
    literal(); rest();
";
const WAKE: &str = "release(Symbol.species);";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-symbol-keys-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("fixture: {error}"),
            }
        }
    }

    fn path(&self) -> PathBuf {
        self.0.join("symbols.sqlite")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn publish(mut group: impl StoreGroup, source: &str, revision: &str) -> u64 {
    let result = run_delivery(&mut group, 1, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = result else {
        panic!("{result:?}: {source}");
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: "19".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    fuel.consumed
}

fn prepare(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_guest_symbols_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 19,
        }],
    )
    .unwrap();
    for source in [BUILD, USE, NAMES, SYMBOLS, SUSPEND, WAKE] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::GuestSymbols)
            .unwrap_or_else(|e| panic!("{e:?}: {source}"));
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::GuestSymbols).unwrap();
    }
    publish(group, BUILD, "prepared");
}

fn outputs(store: &impl Store, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .iter()
        .map(|output| {
            assert_eq!(output.tag, 19);
            output.payload.clone()
        })
        .collect()
}

#[test]
fn own_keys_map_and_saved_iterator_keep_exact_identity_through_cold_reopen() {
    let fixture = Fixture::new();
    let path = fixture.path();
    prepare(&SqliteStore::open(&path).unwrap());
    let cold = SqliteStore::open(&path).unwrap();
    let cold_fuel = publish(cold.begin(Some("prepared")).unwrap(), USE, "used");
    let warm = pigiron::store::MemoryStore::new();
    prepare(&warm);
    assert_eq!(
        publish(warm.begin(Some("prepared")).unwrap(), USE, "used"),
        cold_fuel
    );
    assert_eq!(outputs(&cold, "used"), [vec![1; 7], vec![1]]);
    assert_eq!(outputs(&cold, "used"), outputs(&warm, "used"));
}

#[test]
fn omitted_symbol_key_needs_no_validation_but_selected_key_rejects_missing_metadata() {
    use rusqlite::{params, Connection};

    let fixture = Fixture::new();
    let path = fixture.path();
    prepare(&SqliteStore::open(&path).unwrap());
    let prefix = b"script-symbol-meta/";
    {
        let db = Connection::open(&path).unwrap();
        let latest: Vec<u8> = db.query_row(
            "SELECT key FROM pigiron_record WHERE space=3 AND substr(key,1,?)=? ORDER BY key DESC LIMIT 1",
            params![prefix.len(), prefix],
            |row| row.get(0),
        ).unwrap();
        assert_eq!(
            db.execute(
                "DELETE FROM pigiron_record WHERE space=3 AND key=?",
                [latest]
            )
            .unwrap(),
            1
        );
    }
    let cold = SqliteStore::open(&path).unwrap();
    publish(cold.begin(Some("prepared")).unwrap(), NAMES, "names");
    assert_eq!(outputs(&cold, "names"), [vec![0]]);
    let mut group = cold.begin(Some("names")).unwrap();
    let error = run_delivery(&mut group, 1, SYMBOLS, BUDGET).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(error.diagnostic.contains("Symbol metadata"), "{error:?}");
    drop(group);
    assert_eq!(cold.snapshot().unwrap().unwrap().revision, "names");
}

#[test]
fn saved_computed_literal_and_rest_exclusion_keep_dynamic_symbol_type() {
    let fixture = Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open(&path).unwrap();
        prepare(&store);
        publish(store.begin(Some("prepared")).unwrap(), SUSPEND, "pending");
        assert!(outputs(&store, "pending").is_empty());
    }
    let cold = SqliteStore::open(&path).unwrap();
    publish(cold.begin(Some("pending")).unwrap(), WAKE, "awake");
    assert_eq!(outputs(&cold, "awake"), [vec![1], vec![1]]);
}

#[cfg(feature = "browser-cli")]
#[test]
fn logical_transfer_rejects_dangling_dynamic_key_records_in_both_directions() {
    use pigiron::store::{transfer::LogicalCheckpoint, MemoryStore};

    const LINEAGE: &str = "symbol-keys";
    let store = MemoryStore::new();
    prepare(&store);
    publish(store.begin(Some("prepared")).unwrap(), SUSPEND, "pending");
    let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let reopened =
        MemoryStore::from_checkpoint(LogicalCheckpoint::from_json(&image, LINEAGE).unwrap());
    publish(reopened.begin(Some("pending")).unwrap(), WAKE, "awake");
    assert_eq!(outputs(&reopened, "awake"), [vec![1], vec![1]]);
    for slot in [0x17, 11, 12, 3, 4] {
        let mut tampered = image.clone();
        let points = tampered["points"].as_array_mut().unwrap();
        let index = points
            .iter()
            .position(|row| {
                if row[0][0] != 1 {
                    return false;
                }
                let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
                let value: Vec<u8> = serde_json::from_value(row[1].clone()).unwrap();
                if key.first() != Some(&slot) {
                    return false;
                }
                match slot {
                    0x17 => true,
                    11 => value.get(8) == Some(&0x17),
                    12 => key.get(9) == Some(&0x17),
                    3 => key.get(17) == Some(&0x0c),
                    4 => value.first() == Some(&0x0c),
                    _ => unreachable!(),
                }
            })
            .expect("fixture has each point type");
        points.remove(index);
        let error = LogicalCheckpoint::from_json(&tampered, LINEAGE)
            .err()
            .expect("missing link accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn predecessor_import_rejects_each_isolated_dynamic_key_family() {
    use pigiron::{
        store::{transfer::LogicalCheckpoint, MemoryStore},
        vm::create_array_methods_compartment,
    };
    use serde_json::json;

    const LINEAGE: &str = "predecessor-symbol-keys";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_methods_compartment(&mut group, 1, &[]).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "prepared".into(),
                format_version: "18".into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let identity = u64::MAX.to_be_bytes();
    let nonzero = 1u64.to_be_bytes();
    let zero = 0u64.to_be_bytes();
    let property = [&[0x17u8][..], &nonzero].concat();
    let symbol = [&[0x0cu8][..], &nonzero].concat();
    for (key, record) in [
        ([&[0x17u8][..], &identity, &nonzero].concat(), vec![0]),
        (
            [&[11u8][..], &identity, &zero].concat(),
            [&zero[..], &property].concat(),
        ),
        ([&[12u8][..], &identity, &property].concat(), zero.to_vec()),
        (
            [&[3u8][..], &identity, &zero, &symbol].concat(),
            [&zero[..], &[0]].concat(),
        ),
        ([&[4u8][..], &identity, &zero, &zero].concat(), symbol),
    ] {
        let mut tampered = image.clone();
        tampered["points"]
            .as_array_mut()
            .unwrap()
            .push(json!([[1, key], record]));
        let error = LogicalCheckpoint::from_json(&tampered, LINEAGE)
            .err()
            .expect("isolated future Symbol key accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }
}
