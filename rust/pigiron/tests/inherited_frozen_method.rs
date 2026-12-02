#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, FOR_IN_FORMAT},
    vm::{create_for_in_compartment, evaluate, Evaluation, GuestError},
};

const BUDGET: u64 = 25_000;
const SETUP: &str = "
    function T() {}
    function ownToString() { return 'own'; }
    let original = Object.prototype.toString;
    let instance = new T();
    let unrelated = {};
";
const ASSIGN: &str = "
    'use strict';
    T.prototype.toString = ownToString;
";
const CHECK: &str = "
    {
        let descriptor = Object.getOwnPropertyDescriptor(Object.prototype, 'toString');
        descriptor.value === original && !descriptor.writable && !descriptor.configurable
            && !descriptor.enumerable
            && Object.getOwnPropertyDescriptor(T.prototype, 'toString') === undefined
            && Object.getOwnPropertyDescriptor(instance, 'toString') === undefined
            && T.prototype.toString === original && instance.toString === original
            && unrelated.toString === original && ({}).toString === original
            && unrelated.toString() === '[object Object]';
    }
";
const DEFINE_OWN: &str = "
    {
        let child = new T();
        Object.defineProperty(child, 'toString', {
            value: ownToString, writable: true, configurable: true
        });
        child.toString() === 'own'
            && Object.getOwnPropertyDescriptor(child, 'toString').value === ownToString
            && T.prototype.toString === original && unrelated.toString === original;
    }
";

fn completion(group: &mut impl StoreGroup, source: &str) -> Evaluation {
    evaluate(group, 1, source, BUDGET).unwrap().1.unwrap()
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FOR_IN_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn check_frozen_method(group: &mut impl StoreGroup) {
    for (source, expected) in [
        (CHECK, Evaluation::Completed(Value::Bool(true))),
        (ASSIGN, Evaluation::Abrupt(GuestError::TypeError)),
        (CHECK, Evaluation::Completed(Value::Bool(true))),
        (DEFINE_OWN, Evaluation::Completed(Value::Bool(true))),
        (CHECK, Evaluation::Completed(Value::Bool(true))),
    ] {
        let actual = completion(group, source);
        match (&actual, &expected) {
            (Evaluation::Completed(actual), Evaluation::Completed(expected)) => {
                assert_eq!(actual, expected, "{source}");
            }
            (Evaluation::Abrupt(actual), Evaluation::Abrupt(expected)) => {
                assert_eq!(actual, expected, "{source}");
            }
            _ => panic!("{source}: expected {expected:?}, got {actual:?}"),
        }
    }
}

fn check_before_and_after_reopen<S: Store>(open: impl Fn() -> S) {
    let store = open();
    let mut group = store.begin(None).unwrap();
    create_for_in_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, ASSIGN, CHECK, DEFINE_OWN] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::ForIn).unwrap();
        install_for_profile(&mut group, 1, &artifact, ScriptProfile::ForIn).unwrap();
    }
    assert!(matches!(
        completion(&mut group, SETUP),
        Evaluation::Completed(Value::Undefined)
    ));
    check_frozen_method(&mut group);
    publish(group, "checked");
    drop(store);

    let store = open();
    let mut group = store.begin(Some("checked")).unwrap();
    check_frozen_method(&mut group);
    publish(group, "rechecked");
}

#[test]
fn strict_assignment_to_an_inherited_frozen_method_throws() {
    let store = MemoryStore::new();
    check_before_and_after_reopen(|| store.clone());
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn strict_assignment_to_an_inherited_frozen_method_throws_after_sqlite_reopen() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let fixture = (0..)
        .find_map(|serial| {
            let directory = std::env::temp_dir().join(format!(
                "pigiron-inherited-frozen-method-{}-{serial}",
                std::process::id()
            ));
            match fs::create_dir(&directory) {
                Ok(()) => Some(Fixture(directory)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => panic!("create fixture: {error}"),
            }
        })
        .unwrap();
    check_before_and_after_reopen(|| SqliteStore::open(fixture.0.join("fixture.sqlite")).unwrap());
}
