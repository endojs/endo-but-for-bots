//! Wrapper objects must not supply persistent roles that require brand 01.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "browser-cli",
    not(target_arch = "wasm32")
))]

use std::sync::atomic::{AtomicU64, Ordering};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup, GUEST_SYMBOLS_FORMAT,
    },
    vm::{create_guest_symbols_compartment, run_delivery, DeliveryProgress},
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const WRAPPER: &[u8] = b"script-symbol-wrapper/";
const BUDGET: u64 = 100_000;
const RUN_METHOD: &str = "home.read();";
const WAKE: &str = "release(7);";
const SETUP: &str = "
    const wrapper = Object(Symbol('wrapper'));
    const home = { __proto__: { value: 23 }, read() { return super.value; } };
    let release;
    const gate = new Promise(function (resolve) { release = resolve; });
    async function pending() {
        const result = { ...{ n: 1 }, value: await gate };
        if (result.value !== 7) throw 42;
    }
    pending();
";

struct Directory(std::path::PathBuf);

impl Directory {
    fn create() -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-symbol-roles-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn data(value: &Value) -> Vec<u8> {
    serde_json::from_value(value.clone()).unwrap()
}

fn fixture(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_guest_symbols_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, RUN_METHOD, WAKE] {
        let profile = ScriptProfile::GuestSymbols;
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "pending".into(),
                format_version: GUEST_SYMBOLS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[derive(Debug, Copy, Clone)]
enum Mutation {
    Global,
    MethodHome,
    LiteralOperand,
    LiteralSlot,
    LiteralBrand,
}

#[test]
fn native_and_import_reject_wrappers_as_bare_object_roles() {
    const SLOT: &[u8] = b"script-async-object-literal/";
    for mutation in [
        Mutation::Global,
        Mutation::MethodHome,
        Mutation::LiteralOperand,
        Mutation::LiteralSlot,
        Mutation::LiteralBrand,
    ] {
        let dir = Directory::create();
        let path = dir.0.join("checkpoint.sqlite");
        let store = SqliteStore::open(&path).unwrap();
        fixture(&store);
        let mirror = MemoryStore::new();
        fixture(&mirror);
        let mut image = mirror.export_checkpoint("symbol roles").unwrap().to_json();
        LogicalCheckpoint::from_json(&image, "symbol roles").unwrap();
        let source = match mutation {
            Mutation::Global | Mutation::MethodHome => RUN_METHOD,
            Mutation::LiteralOperand | Mutation::LiteralSlot | Mutation::LiteralBrand => WAKE,
        };
        let mut baseline = store.begin(Some("pending")).unwrap();
        assert!(matches!(
            run_delivery(&mut baseline, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        baseline.discard().unwrap();

        let rows = image["points"].as_array_mut().unwrap();
        let address = |row: &Value| data(&row[0][1]);
        let wrapper = rows
            .iter()
            .find_map(|row| {
                let key = address(row);
                key.strip_prefix(WRAPPER).map(<[u8]>::to_vec)
            })
            .unwrap();
        let (slot_key, slot_data) = rows
            .iter()
            .find_map(|row| {
                let key = address(row);
                key.starts_with(SLOT).then(|| (key, data(&row[1])))
            })
            .unwrap();
        let frame = &slot_key[SLOT.len()..SLOT.len() + 8];
        let target = &slot_data[8..16];
        let operand = u32::from_be_bytes(slot_data[4..8].try_into().unwrap());
        let operand_key = [
            b"script-async-value/".as_slice(),
            frame,
            &(2 + operand).to_be_bytes(),
        ]
        .concat();
        let (key, value, native_diagnostic) = match mutation {
            Mutation::Global => (
                [b"script-global/".as_slice(), &1u64.to_be_bytes()].concat(),
                wrapper,
                "global",
            ),
            Mutation::MethodHome => (
                rows.iter()
                    .map(address)
                    .find(|key| key.starts_with(b"script-method-home/"))
                    .unwrap(),
                wrapper,
                "method home",
            ),
            Mutation::LiteralOperand => (
                operand_key.clone(),
                [&[6], wrapper.as_slice()].concat(),
                "object literal slot",
            ),
            Mutation::LiteralSlot => (
                slot_key.clone(),
                [&slot_data[..8], wrapper.as_slice()].concat(),
                "object literal slot",
            ),
            Mutation::LiteralBrand => {
                ([&[1], target].concat(), vec![0x11], "object literal target")
            }
        };
        let row = rows.iter().position(|row| address(row) == key).unwrap();
        let old = data(&rows[row][1]);
        assert_ne!(old, value);
        if matches!(mutation, Mutation::LiteralBrand) {
            assert_eq!(old, [1]);
            let saved_operand = rows.iter().find(|row| address(row) == operand_key).unwrap();
            assert_eq!(data(&saved_operand[1]), [&[6], target].concat());
            assert!(rows.iter().any(|row| {
                address(row) == [b"script-object-literal-owner/".as_slice(), target].concat()
            }));
        }
        rows[row][1] = json!(&value);
        let import_error = LogicalCheckpoint::from_json(&image, "symbol roles")
            .err()
            .unwrap();
        assert_eq!(import_error.kind, StoreErrorKind::Corrupt, "{mutation:?}");
        assert!(
            import_error.diagnostic.contains(match mutation {
                Mutation::MethodHome => "transferred home",
                Mutation::LiteralOperand | Mutation::LiteralSlot | Mutation::LiteralBrand =>
                    "private object literal target",
                Mutation::Global => native_diagnostic,
            }),
            "{mutation:?}: {import_error:?}"
        );

        drop(store);
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE pigiron_record SET value=?1 WHERE key=?2",
                params![value, key]
            )
            .unwrap(),
            1
        );
        drop(db);
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("pending")).unwrap();
        let error = run_delivery(&mut group, 1, source, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{mutation:?}");
        assert!(
            error.diagnostic.contains(native_diagnostic),
            "{mutation:?}: {error:?}"
        );
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap().unwrap().revision, "pending");
    }
}
