use super::*;
use crate::compiler::ScriptProfile;
use crate::{
    heap::test_trace::Traced,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        Change, MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup,
        WEAK_COLLECTIONS_FORMAT,
    },
    vm::{create_weak_collections_compartment, run_delivery, DeliveryProgress},
};

const SOURCE: &str = r"
    const map = new WeakMap();
    const k1 = {}, k2 = {}, k3 = {}, k4 = {}, k5 = {};
    function Outer() { return () => new.target; }
    map.set(k1, new Outer());
    class Base {}
    class Child extends Base {
        constructor() {
            super();
            map.set(k2, () => this);
        }
        instanceArrow = () => super.marker;
        ['computed'] = 17;
        #hidden() { return this.computed; }
        method() { return this.#hidden(); }
    }
    const child = new Child();
    map.set(k3, Child);
    map.set(k4, child.method);
    map.set(k5, child.instanceArrow);
    Child.prototype.method = null;
";

const ABANDONED_SOURCE: &str = r"
    const abandonedKey = {};
    function failComputed() { throw 1; }
    try {
        class Abandoned {
            #private;
            [(map.set(abandonedKey, () => Abandoned), failComputed())]() {}
        }
    } catch {}
";

fn exercise(store: &impl Store) {
    let profile = ScriptProfile::WeakCollections67;
    let artifact = compile_artifact_for_profile(SOURCE, profile).unwrap();
    for removed in [
        Some(ARROW_RECEIVER_PREFIX),
        Some(arrow_new_target::ARROW_NEW_TARGET_PREFIX),
        Some(derived::DERIVED_ARROW_PREFIX),
        Some(classes::CLASS_CONSTRUCTOR_PREFIX),
        Some(classes::CLASS_MEMBER_PREFIX),
        Some(classes::CLASS_ELEMENT_ARROW_PREFIX),
        Some(classes::CLASS_FIELD_KEY_PREFIX),
        Some(private_classes::PRIVATE_CLASS_METHOD_PREFIX),
        None,
    ] {
        let mut group = store.begin(None).unwrap();
        create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        if removed.is_none() {
            let abandoned = compile_artifact_for_profile(ABANDONED_SOURCE, profile).unwrap();
            install_for_profile(&mut group, 1, &abandoned, profile).unwrap();
        }
        let mut group = Traced::new(group);
        let progress = run_delivery(&mut group, 1, SOURCE, 100_000).unwrap();
        assert!(
            matches!(progress, DeliveryProgress::Quiescent { .. }),
            "{progress:?}"
        );
        if let Some(prefix) = removed {
            let key = group
                .writes
                .iter()
                .flatten()
                .rev()
                .find_map(|change| match change {
                    Change::Put(key, _) if key.key.starts_with(prefix) => Some(key.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing test slot {prefix:?}"));
            group.stage_group(&[Change::Delete(key)]).unwrap();
        } else {
            let progress = run_delivery(&mut group, 1, ABANDONED_SOURCE, 100_000).unwrap();
            assert!(
                matches!(progress, DeliveryProgress::Quiescent { .. }),
                "{progress:?}"
            );
            assert!(group.writes.iter().flatten().any(|change| {
                matches!(change, Change::Put(key, record)
                    if key.key.starts_with(classes::CLASS_CONSTRUCTOR_PREFIX)
                        && classes::ClassConstructor::decode(record).unwrap().lifecycle
                            == classes::ClassLifecycle::Abandoned)
            }));
        }
        let result = group.commit(
            NextHead {
                revision: "closures".into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        );
        if let Some(prefix) = removed {
            assert!(
                matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
                "{prefix:?}: {result:?}",
            );
            assert!(store.snapshot().unwrap().is_none());
        } else {
            assert!(matches!(result, Publication::Committed(_)), "{result:?}");
        }
    }
}

#[test]
fn memory_weak_publication_checks_verified_function_slots() {
    exercise(&MemoryStore::new());
}

#[test]
#[cfg(feature = "native-sqlite")]
fn sqlite_weak_publication_checks_verified_function_slots() {
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "pigiron-weak-function-slots-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let _cleanup = Cleanup(path.clone());
    let store =
        crate::sqlite::SqliteStore::open_weak_collections(path.join("test.sqlite")).unwrap();
    exercise(&store);
}
