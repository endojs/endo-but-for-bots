//! Native profile boundaries for persisted Array reducers and their admitted Code.
#![cfg(all(
    feature = "native-sqlite",
    feature = "checkpoint-transfer",
    not(target_arch = "wasm32")
))]
#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreErrorKind, StoreGroup},
    vm::{
        create_array_reduction_compartment, create_named_async_functions_compartment, run_delivery,
        DeliveryProgress,
    },
};
use rusqlite::{params, Connection};

#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;

const LINEAGE: &str = "array-reduction-transfer";
const LOAD: &str = "if (typeof globalThis.kept !== 'function') throw 1;";

// check: ARRRED-REPLAY-1
#[test]
fn base_handoff_selects_exact_code_and_reducer_identities() {
    for (profile, source, expected) in [
        (
            ScriptProfile::NamedAsyncFunctions52,
            "globalThis.kept = Array.prototype.every;",
            "Array.prototype.every",
        ),
        (
            ScriptProfile::ArrayReduction53,
            "globalThis.kept = Array.prototype.reduceRight;",
            "Array.prototype.reduceRight",
        ),
    ] {
        let dir = cold::Fixture::new();
        let path = dir.path();
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        let other = match profile {
            ScriptProfile::NamedAsyncFunctions52 => {
                create_named_async_functions_compartment(&mut group, 1, &[]).unwrap();
                ScriptProfile::ArrayReduction53
            }
            _ => {
                create_array_reduction_compartment(&mut group, 1, &[]).unwrap();
                ScriptProfile::NamedAsyncFunctions52
            }
        };
        let foreign = compile_artifact_for_profile(LOAD, other).unwrap();
        assert!(install_for_profile(&mut group, 1, &foreign, other).is_err());
        for script in [source, LOAD] {
            let code = compile_artifact_for_profile(script, profile).unwrap();
            assert_eq!(
                &code.bytes()[8..20],
                &[2, 0, profile as u8, 0, 1, 0, 0, 0, 0, 0, 0, 0]
            );
            install_for_profile(&mut group, 1, &code, profile).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, script, 10_000).unwrap(),
                DeliveryProgress::Quiescent { .. }
            ));
        }
        let format = group.checkpoint_format().to_owned();
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: "seed".into(),
                    format_version: format,
                    consumer: vec![]
                },
                &[]
            ),
            Publication::Committed(_)
        ));
        let head = store.snapshot().unwrap().unwrap();
        let image = store.export_transfer(LINEAGE).unwrap();
        let destination_dir = cold::Fixture::new();
        let adopted = SqliteStore::open(destination_dir.path()).unwrap();
        adopted.import_transfer(&image, LINEAGE).unwrap();
        assert_eq!(adopted.snapshot().unwrap().unwrap(), head);
        let mut group = adopted.begin(Some("seed")).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, LOAD, 10_000).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
        group.discard().unwrap();

        // Each ordinary-property record ends in the tagged UTF-8 intrinsic name.
        let db = Connection::open(&path).unwrap();
        let suffix = [b"\x07\x11".as_slice(), expected.as_bytes()].concat();
        let (key, bytes): (Vec<u8>, Vec<u8>) = db
            .query_row(
                "SELECT key,value FROM pigiron_record WHERE space=1 AND substr(value,-?1)=?2",
                params![suffix.len(), suffix],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        for malformed in if profile == ScriptProfile::NamedAsyncFunctions52 {
            ["Array.prototype.reduce", "Array.prototype.reduceRight"]
        } else {
            [
                "Array.prototype.reduceright",
                "Array.prototype.reduceRight\0",
            ]
        } {
            let mut damaged = bytes[..bytes.len() - expected.len()].to_vec();
            damaged.extend_from_slice(malformed.as_bytes());
            assert_eq!(
                db.execute(
                    "UPDATE pigiron_record SET value=?1 WHERE space=1 AND key=?2",
                    params![damaged, key]
                )
                .unwrap(),
                1
            );
            assert!(
                matches!(store.export_transfer(LINEAGE), Err(e) if e.kind == StoreErrorKind::Corrupt),
                "{profile:?} accepted {malformed:?}"
            );
            let mut reader = store.begin(Some("seed")).unwrap();
            assert!(
                matches!(run_delivery(&mut reader, 1, LOAD, 10_000), Err(e) if e.kind == StoreErrorKind::Corrupt)
            );
            reader.discard().unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), head);
        }
    }
}
