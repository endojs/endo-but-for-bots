//! Native transfer admission for the Array string conversion tuple.

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::{
    compiler::ScriptProfile,
    heap::{Heap, Native, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{NextHead, Publication, StoreGroup},
    vm::{
        create_array_prototype_to_string_compartment, create_string_from_code_point_compartment,
        initialize_consumer_for_profile, Lineage,
    },
};

use super::*;

const LINEAGE: &str = "3838383838383838383838383838383838383838383838383838383838383838";
const ARRAY: &[u8] = b"\x07\x11Array.prototype.toString";
const JOIN: &[u8] = b"\x07\x11TypedArray.prototype.join";
const NONCANONICAL_ALIAS: &[u8] = b"\x07\x11TypedArray.prototype.toString";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "pigiron-array-string-import-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create SQLite transfer fixture: {error}"),
            }
        }
    }

    fn open(&self) -> SqliteStore {
        SqliteStore::open(self.0.join("checkpoint.sqlite")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn named_root(name: &str) -> PointKey {
    PointKey {
        space: Space::Root,
        key: [b"heap:", name.as_bytes()].concat(),
    }
}

fn export(source: &SqliteStore, successor: bool, enrolled: bool) -> LogicalCheckpoint {
    let profile = if successor {
        ScriptProfile::ArrayPrototypeToString56
    } else {
        ScriptProfile::StringFromCodePoint55
    };
    let mut group = source.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, Lineage::new([56; 32]), profile).unwrap();
    }
    let (array_method, join_method) = if successor {
        create_array_prototype_to_string_compartment(&mut group, 1, &[]).unwrap();
        ("Array.prototype.toString", "TypedArray.prototype.join")
    } else {
        create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
        ("Object.prototype.toString", "Array.prototype.join")
    };
    let artifact = compile_artifact_for_profile("true;", profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    group.begin_delivery().unwrap();
    for (name, method) in [("array", array_method), ("join", join_method)] {
        let id = profile.manifest().intrinsic(method).unwrap();
        let value = Value::Native(Native::from_manifest_id(id));
        Heap::new(&mut group).set_root(name, &value).unwrap();
    }
    group.finish_delivery().unwrap();

    let format_version = group.checkpoint_format().to_owned();
    let outcome = group.commit(
        NextHead {
            revision: "candidate".into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)));
    source.export_transfer(LINEAGE).unwrap()
}

fn copy_checkpoint(checkpoint: &LogicalCheckpoint) -> LogicalCheckpoint {
    LogicalCheckpoint {
        lineage: checkpoint.lineage.clone(),
        head: checkpoint.head.clone(),
        points: checkpoint.points.clone(),
        history: checkpoint.history.clone(),
        batches: checkpoint.batches.clone(),
    }
}

fn reject_import(
    destination: &SqliteStore,
    checkpoint: &LogicalCheckpoint,
    kind: StoreErrorKind,
    diagnostic: &str,
) {
    // Modify the typed image directly so the test reaches native import
    // validation independently of the JSON decoder's equivalent checks.
    let error = destination
        .import_transfer(checkpoint, LINEAGE)
        .unwrap_err();
    assert_eq!(error.kind, kind, "{error:?}");
    assert!(error.diagnostic.contains(diagnostic), "{error:?}");
    assert!(destination.snapshot().unwrap().is_none());
}

#[test]
fn array_string_import_rejects_noncanonical_alias_and_new_values_in_55() {
    for enrolled in [false, true] {
        let new_fixture = Fixture::new();
        let new = export(&new_fixture.open(), true, enrolled);
        let old_fixture = Fixture::new();
        let old = export(&old_fixture.open(), false, enrolled);
        assert_eq!(new.points[&named_root("array")], ARRAY);
        assert_eq!(new.points[&named_root("join")], JOIN);

        let destination_fixture = Fixture::new();
        let destination = destination_fixture.open();
        let mut invalid = copy_checkpoint(&new);
        invalid
            .points
            .insert(named_root("array"), NONCANONICAL_ALIAS.to_vec());
        reject_import(
            &destination,
            &invalid,
            StoreErrorKind::Corrupt,
            "unknown intrinsic identity",
        );
        for reference in [ARRAY, JOIN] {
            let mut invalid = copy_checkpoint(&old);
            invalid
                .points
                .insert(named_root("array"), reference.to_vec());
            reject_import(
                &destination,
                &invalid,
                StoreErrorKind::Corrupt,
                "unknown intrinsic identity",
            );
        }
        // A normal import to the same destination must still be possible.
        destination.import_transfer(&new, LINEAGE).unwrap();
        assert_eq!(destination.snapshot().unwrap(), Some(new.head));
    }
}

#[test]
fn array_string_import_authenticates_checkpoint_and_script_tuple_fields() {
    for enrolled in [false, true] {
        let source_fixture = Fixture::new();
        let current = export(&source_fixture.open(), true, enrolled);
        let destination_fixture = Fixture::new();
        let destination = destination_fixture.open();
        let artifact = current
            .points
            .keys()
            .find(|point| point.space == Space::Code)
            .unwrap();
        assert_eq!(
            &current.points[artifact][..20],
            b"PIGIRON\0\x02\0\x38\0\x01\0\0\0\0\0\0\0"
        );
        for (offset, value) in [(8, 1), (10, 55), (12, 2), (19, 1)] {
            let mut invalid = copy_checkpoint(&current);
            invalid.points.get_mut(artifact).unwrap()[offset] = value;
            reject_import(
                &destination,
                &invalid,
                StoreErrorKind::Corrupt,
                "invalid transfer artifact",
            );
        }

        let mut invalid = copy_checkpoint(&current);
        invalid.head.format_version.push_str("-unknown");
        reject_import(
            &destination,
            &invalid,
            StoreErrorKind::UnsupportedFormat,
            "SQLite transfer",
        );
        let mut invalid = copy_checkpoint(&current);
        invalid.head.format_version = if enrolled {
            ARRAY_PROTOTYPE_TO_STRING_FORMAT.into()
        } else {
            ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT.into()
        };
        invalid
            .history
            .get_mut(&invalid.head.revision)
            .unwrap()
            .head = invalid.head.clone();
        let diagnostic = if enrolled {
            "reserved consumer point"
        } else {
            "consumer lineage"
        };
        reject_import(&destination, &invalid, StoreErrorKind::Corrupt, diagnostic);
        destination.import_transfer(&current, LINEAGE).unwrap();
        assert_eq!(destination.snapshot().unwrap(), Some(current.head));
    }
}

#[cfg(feature = "conformance-cli")]
mod proxy;

#[test]
fn sqlite_transfer_refuses_object_enumeration_format_before_installing() {
    let fixture = Fixture::new();
    let destination = fixture.open();
    let head = Head {
        revision: "candidate".into(),
        format_version: crate::store::OBJECT_ENUMERATION_FORMAT.into(),
        frontier: "0".into(),
        consumer: Vec::new(),
    };
    let image = LogicalCheckpoint {
        lineage: LINEAGE.into(),
        history: BTreeMap::from([(
            head.revision.clone(),
            HistoryEntry {
                head: head.clone(),
                parent: None,
            },
        )]),
        head,
        points: BTreeMap::new(),
        batches: BTreeMap::new(),
    };
    assert_eq!(
        destination
            .import_transfer(&image, LINEAGE)
            .unwrap_err()
            .kind,
        StoreErrorKind::UnsupportedFormat,
    );
    assert!(destination.snapshot().unwrap().is_none());
}
