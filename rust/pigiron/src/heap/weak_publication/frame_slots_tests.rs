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
    ("try { return {}; } finally { await gate; }", b"script-async-pending/"),
    ("for (const item of [{}]) { await gate; }", b"script-async-for-of/"),
    ("for (const key in { x: 1 }) { await gate; }", b"script-for-in-visit/"),
    ("let [value = await gate] = [];", b"script-async-binding-iterator/"),
    ("let value; value += await gate;", b"script-async-binding-reference/"),
    ("return [...[{}], await gate];", b"script-spread-entry/"),
    ("return { ...{}, value: await gate };", b"script-object-literal-owner/"),
    ("return class { [await gate]() {} };", b"script-class-builder-owner/"),
    ("return class extends (await gate) {};", b"script-derived-heritage-owner/"),
    ("return class { ['field'] = 1; [await gate]() {} };", b"script-class-field-key/"),
    (
        "for await (const item of { [Symbol.asyncIterator]() { return this; }, next() { return gate; } }) {}",
        b"script-async-for-of/",
    ),
    (
        "for await (const item of { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1 }; }, return() { return gate; } }) { break; }",
        b"script-async-iterator-close/",
    ),
];

fn exercise(store: &impl Store, body: &str, prefix: &[u8], fault: Option<fn(&mut Vec<u8>)>) {
    let mut group = store.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    let source = format!(
        "const weak = new WeakMap(), key = {{}};\n\
         (function () {{\n\
             const gate = new Promise(resolve => {{}});\n\
             async function task() {{ {body} }}\n\
             task();\n\
             weak.set(key, gate);\n\
         }})();"
    );
    let profile = ScriptProfile::WeakCollections67;
    let artifact = compile_artifact_for_profile(&source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let mut group = Traced::new(group);
    assert!(matches!(
        run_delivery(&mut group, 1, &source, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let (point, mut record) = group
        .writes
        .iter()
        .flatten()
        .find_map(|change| match change {
            Change::Put(key, data) if key.key.starts_with(prefix) => {
                Some((key.clone(), data.clone()))
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "missing staged {:?} for {body}",
                String::from_utf8_lossy(prefix)
            )
        });
    if let Some(corrupt) = fault {
        corrupt(&mut record);
        let change = if record.is_empty() {
            Change::Delete(point)
        } else {
            Change::Put(point, record)
        };
        group.begin_delivery().unwrap();
        group.stage(&[change], &[]).unwrap();
        group.finish_delivery().unwrap();
    }
    let publication = group.commit(
        NextHead {
            revision: "slots".into(),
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
fn memory_weak_publication_checks_specialized_frame_slots() {
    for (body, prefix, fault) in cases() {
        exercise(&MemoryStore::new(), body, prefix, fault);
    }
}

type Fault = fn(&mut Vec<u8>);

fn cases() -> impl Iterator<Item = (&'static str, &'static [u8], Option<Fault>)> {
    CASES
        .iter()
        .flat_map(|&(body, prefix)| {
            [
                (body, prefix, None),
                (body, prefix, Some(Vec::clear as Fault)),
            ]
        })
        .chain([
            (
                "return { ...{}, value: await gate };",
                b"script-object-literal-owner/".as_slice(),
                Some((|record| record[11] = 1) as Fault),
            ),
            (
                "for (const key in { x: 1 }) { await gate; }",
                b"script-for-in-seen/".as_slice(),
                Some((|record| record[3] = 1) as Fault),
            ),
            (
                "return [...[{}], await gate];",
                b"script-spread-entry/".as_slice(),
                Some((|record| record[3] = 1) as Fault),
            ),
            (
                "let value; value += await gate;",
                b"script-async-binding-reference/".as_slice(),
                Some(
                    (|record| {
                        record.truncate(5);
                        record[4] = 1;
                    }) as Fault,
                ),
            ),
        ])
}

// check: WEAK67-DURABLE-1
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_weak_publication_checks_specialized_frame_slots() {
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
        "pigiron-weak-frame-slots-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let _cleanup = Cleanup(path.clone());
    for (case, (body, prefix, fault)) in cases().enumerate() {
        let store =
            crate::sqlite::SqliteStore::open_weak_collections(path.join(format!("{case}.sqlite")))
                .unwrap();
        exercise(&store, body, prefix, fault);
    }
}
