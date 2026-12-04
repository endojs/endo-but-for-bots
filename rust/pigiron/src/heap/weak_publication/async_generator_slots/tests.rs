use crate::{
    compiler::ScriptProfile,
    heap::test_trace::Traced,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        Change, MemoryStore, NextHead, Publication, Store, StoreErrorKind, StoreGroup,
        WEAK_COLLECTIONS_FORMAT,
    },
    vm::{create_weak_collections_compartment, run_delivery, DeliveryProgress},
};

const CASES: &[(&str, &[u8])] = &[
    ("gen = (async function* (x) { yield x; })({});", b"script-async-generator-scope/"),
    ("gen = (async function* () { yield* [{}]; })(); gen.next();", b"script-async-generator-delegate/"),
    ("gen = (async function* () { await gate; })(); gen.next(); gen.next({});", b"script-async-generator-request/"),
    ("gen = (async function* () { await gate; })(); gen.next();", b"script-async-generator-await-owner/"),
    ("gen = (async function* () {})(); gen.return(gate);", b"script-async-generator-drain/"),
    ("gen = (async function* () {})(); gen.return(gate);", b"script-async-generator-handler/"),
    ("gen = (async function* () {})(); gen.next();", b"script-async-generator/"),
    (
        "gen = (async function* () { for await (const item of { [Symbol.asyncIterator]() { return this; }, next() { return gate; } }) {} })(); gen.next();",
        b"script-async-generator-for-of/",
    ),
    (
        "gen = (async function* () { for await (const item of { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1 }; }, return() { return gate; } }) { break; } })(); gen.next();",
        b"script-async-generator-close/",
    ),
];

type Fault = fn(Vec<u8>) -> Option<Vec<u8>>;

fn cases() -> impl Iterator<Item = (&'static str, &'static [u8], Option<Fault>)> {
    CASES
        .iter()
        .flat_map(|&(body, prefix)| {
            [
                (body, prefix, None),
                (body, prefix, Some((|_| None) as Fault)),
            ]
        })
        .chain([
            (
                CASES[0].0,
                b"script-async-generator-frame/".as_slice(),
                Some(
                    (|mut raw: Vec<u8>| {
                        raw[15] = 1; // SuspendedStart owns no request.
                        Some(raw)
                    }) as Fault,
                ),
            ),
            (
                CASES[2].0,
                b"script-async-generator-capability/".as_slice(),
                Some(
                    (|mut raw: Vec<u8>| {
                        raw[8..].copy_from_slice(&u64::MAX.to_be_bytes());
                        Some(raw)
                    }) as Fault,
                ),
            ),
            (
                CASES[2].0,
                b"script-async-generator-request/".as_slice(),
                Some(
                    (|mut raw: Vec<u8>| {
                        raw.truncate(9);
                        raw.push(6); // Object reference.
                        raw.extend(u64::MAX.to_be_bytes());
                        Some(raw)
                    }) as Fault,
                ),
            ),
            (
                CASES[4].0,
                b"script-async-generator-handler/".as_slice(),
                Some(
                    (|mut raw: Vec<u8>| {
                        raw[0] ^= 1;
                        Some(raw)
                    }) as Fault,
                ),
            ),
        ])
}

fn exercise(store: &impl Store, body: &str, prefix: &[u8], fault: Option<Fault>) {
    let mut group = store.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    let source = format!(
        "const weak = new WeakMap(), key = {{}}, gate = new Promise(resolve => {{}});
         let gen;
         {body}
         weak.set(key, gen);"
    );
    let profile = ScriptProfile::WeakCollections67;
    let artifact = compile_artifact_for_profile(&source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let mut group = Traced::new(group);
    assert!(matches!(
        run_delivery(&mut group, 1, &source, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let point = group
        .writes
        .iter()
        .flatten()
        .rev()
        .find_map(|change| match change {
            Change::Put(key, _) if key.key.starts_with(prefix) => Some(key.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing staged {prefix:?} for {body}"));
    let raw = group.read_bounded(&point, 256).unwrap().unwrap();
    if let Some(fault) = fault {
        let change = match fault(raw) {
            Some(raw) => Change::Put(point, raw),
            None => Change::Delete(point),
        };
        group.begin_delivery().unwrap();
        group.stage(&[change], &[]).unwrap();
        group.finish_delivery().unwrap();
    }
    let publication = group.commit(
        NextHead {
            revision: "async-generator-slots".into(),
            format_version: WEAK_COLLECTIONS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    if fault.is_some() {
        assert!(
            matches!(&publication, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
            "{body}: {publication:?}"
        );
        assert!(store.snapshot().unwrap().is_none());
    } else {
        assert!(
            matches!(publication, Publication::Committed(_)),
            "{body}: {publication:?}"
        );
    }
}

// check: WEAK67-DURABLE-1
#[test]
fn memory_weak_publication_checks_async_generator_slots() {
    for (body, prefix, fault) in cases() {
        exercise(&MemoryStore::new(), body, prefix, fault);
    }
}

// check: WEAK67-DURABLE-1
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_weak_publication_checks_async_generator_slots() {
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
        "pigiron-weak-async-generator-slots-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let _cleanup = Cleanup(path.clone());
    for (case, (body, prefix, fault)) in cases().enumerate() {
        let store =
            crate::sqlite::SqliteStore::open_weak_collections(path.join(format!("{case}.db")))
                .unwrap();
        exercise(&store, body, prefix, fault);
    }
}
