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
use pigiron_promise_codec::encode_promise_state;
use pigiron_promise_jobs::PromiseState;

const SETUP: &str = r#"
    const weak = new WeakMap(), pKey = {}, gKey = {}, agKey = {};
    const pending = new Promise(() => {});
    pending.then(() => {});
    function* values() { yield 7; }
    async function* asyncValues() { yield await pending; }
    const generator = values(), asyncGenerator = asyncValues();
"#;

const ENROLL: &str = r#"
    pending.then(() => {});
    weak.set(pKey, pending);
    weak.set(gKey, generator);
    weak.set(agKey, asyncGenerator);
"#;

const QUEUE: &str = "weak.set(agKey, asyncGenerator); asyncGenerator.next();";

const OBSERVE: &str = r#"
    weak.get(pKey) === pending && weak.get(gKey).next().value === 7
        && weak.get(agKey) === asyncGenerator;
"#;

#[derive(Debug, Clone, Copy)]
enum Fault {
    None,
    DeletePromiseState,
    OverstatePromiseCount,
    DeleteHistoricalReaction,
    DeleteGeneratorFrame,
    DeleteAsyncGeneratorHeader,
    DeleteAsyncGeneratorFrame,
    ValidAsyncRequest,
    DeleteAsyncRequest,
}

const CASES: &[Fault] = &[
    Fault::None,
    Fault::DeletePromiseState,
    Fault::OverstatePromiseCount,
    Fault::DeleteHistoricalReaction,
    Fault::DeleteGeneratorFrame,
    Fault::DeleteAsyncGeneratorHeader,
    Fault::DeleteAsyncGeneratorFrame,
    Fault::ValidAsyncRequest,
    Fault::DeleteAsyncRequest,
];

fn commit(group: impl StoreGroup, revision: &str) -> Publication {
    group.commit(
        NextHead {
            revision: revision.into(),
            format_version: WEAK_COLLECTIONS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    )
}

fn run(group: &mut impl StoreGroup, source: &str) {
    let result = run_delivery(group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn exercise<S: Store>(open: impl Fn() -> S, fault: Fault) {
    let store = open();
    let mut group = store.begin(None).unwrap();
    create_weak_collections_compartment(&mut group, 1, &[]).unwrap();
    let profile = ScriptProfile::WeakCollections67;
    for source in [SETUP, ENROLL, QUEUE, OBSERVE] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let mut group = Traced::new(group);
    run(&mut group, SETUP);

    let staged = |prefix: &[u8]| {
        group
            .writes
            .iter()
            .flatten()
            .rev()
            .find_map(|change| match change {
                Change::Put(key, value) if key.key.starts_with(prefix) => {
                    Some((key.clone(), value.clone()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing point starting with {prefix:?}"))
    };
    let (promise_state, _) = staged(b"promise/\x01");
    let (old_reaction, _) = staged(b"promise/\x03");
    let (generator_frame, frame) = staged(b"script-generator-frame/");
    let (async_header, _) = staged(b"script-async-generator/");
    let (async_frame, async_frame_record) = staged(b"script-async-generator-frame/");
    let Publication::Committed(_) = commit(group, "base") else {
        panic!("setup failed");
    };
    let previous = store.snapshot().unwrap().unwrap();
    drop(store);

    let store = open();
    let mut group = Traced::new(store.begin(Some("base")).unwrap());
    run(&mut group, ENROLL);
    if matches!(fault, Fault::ValidAsyncRequest | Fault::DeleteAsyncRequest) {
        run(&mut group, QUEUE);
    }
    let changes = match fault {
        Fault::None => vec![
            Change::Put(generator_frame, frame),
            Change::Put(async_frame, async_frame_record),
        ],
        Fault::DeletePromiseState => vec![Change::Delete(promise_state)],
        Fault::OverstatePromiseCount => vec![Change::Put(
            promise_state,
            encode_promise_state(PromiseState::Pending { count: 3 })
                .as_slice()
                .to_vec(),
        )],
        Fault::DeleteHistoricalReaction => vec![Change::Delete(old_reaction)],
        Fault::DeleteGeneratorFrame => vec![Change::Delete(generator_frame)],
        Fault::DeleteAsyncGeneratorHeader => vec![Change::Delete(async_header)],
        Fault::DeleteAsyncGeneratorFrame => vec![Change::Delete(async_frame)],
        Fault::ValidAsyncRequest => vec![],
        Fault::DeleteAsyncRequest => {
            let request = group
                .writes
                .iter()
                .flatten()
                .find_map(|change| match change {
                    Change::Put(key, _)
                        if key.key.starts_with(b"script-async-generator-request/") =>
                    {
                        Some(key.clone())
                    }
                    _ => None,
                })
                .expect("staged async request");
            vec![Change::Delete(request)]
        }
    };
    group.stage_group(&changes).unwrap();
    let result = commit(group, "enrolled");
    if matches!(fault, Fault::None | Fault::ValidAsyncRequest) {
        assert!(matches!(result, Publication::Committed(_)), "{result:?}");
        drop(store);
        let store = open();
        let mut group = store.begin(Some("enrolled")).unwrap();
        #[cfg(feature = "conformance-cli")]
        {
            let (progress, result) =
                crate::vm::evaluate(&mut group, 1, OBSERVE, 1_000_000).unwrap();
            assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
            assert!(
                matches!(
                    result,
                    Some(crate::vm::Evaluation::Completed(crate::heap::Value::Bool(
                        true
                    )))
                ),
                "{result:?}"
            );
        }
        #[cfg(not(feature = "conformance-cli"))]
        run(&mut group, OBSERVE);
    } else {
        assert!(
            matches!(&result, Publication::Failed(error) if error.kind == StoreErrorKind::Corrupt),
            "{fault:?}: {result:?}"
        );
        assert_eq!(store.snapshot().unwrap(), Some(previous));
    }
}

// check: WEAK67-DURABLE-1
#[test]
fn memory_rechecks_staged_execution_of_old_weak_endpoints() {
    for &fault in CASES {
        let store = MemoryStore::new();
        exercise(|| store.clone(), fault);
    }
}

// check: WEAK67-DURABLE-1
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_rechecks_staged_execution_of_old_weak_endpoints() {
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
        "pigiron-weak-staged-execution-{}-{nonce}",
        std::process::id(),
    ));
    std::fs::create_dir(&path).unwrap();
    let _cleanup = Cleanup(path.clone());
    for (case, &fault) in CASES.iter().enumerate() {
        let database = path.join(format!("{case}.sqlite"));
        exercise(
            || crate::sqlite::SqliteStore::open_weak_collections(&database).unwrap(),
            fault,
        );
    }
}

// check: WEAK67-DURABLE-1
#[test]
fn staged_promise_state_never_reads_untouched_reaction_bodies() {
    use crate::{
        heap::{
            encode_value, object_key, promise, weak::SET_MEMBERSHIP, Object, ObjectId, Value,
            OBJECT_ALLOCATION_KEY,
        },
        store::Space,
    };
    use pigiron_promise_jobs::PromiseId;

    let profile = ScriptProfile::WeakCollections67;
    let owner = ObjectId::from_bytes(1u64.to_be_bytes());
    let promise = ObjectId::from_bytes(2u64.to_be_bytes());
    let mut entry = object_key(owner, SET_MEMBERSHIP);
    entry.key.extend(encode_value(&Value::Object(promise)));
    let state = promise::execution(pigiron_promise_codec::promise_state_key(PromiseId(2)));
    let record = encode_promise_state(PromiseState::Pending {
        count: promise::MAX_PROMISE_REACTIONS,
    });
    let entry_summary = super::super::summarize(profile, &entry, Some(&[1])).unwrap();
    let state_summary = super::super::summarize(profile, &state, Some(record.as_slice())).unwrap();
    let owner_header = object_key(owner, 1);
    let promise_header = object_key(promise, 1);

    super::super::validate(
        profile,
        [(&entry, &entry_summary), (&state, &state_summary)],
        |key, _| {
            let value = if *key == owner_header {
                Object::WeakSet.encode()
            } else if *key == promise_header {
                Object::Promise.encode()
            } else if *key == state {
                record.as_slice().to_vec()
            } else {
                assert_eq!(key.space, Space::Allocation);
                assert_eq!(key.key, OBJECT_ALLOCATION_KEY);
                promise.to_bytes().to_vec()
            };
            Ok(Some(value))
        },
        |key| {
            assert_eq!(*key, promise_header);
            Ok(Some(1))
        },
        |key, max| {
            assert_eq!(*key, state);
            assert_eq!(max, 9);
            Ok(Some(record.as_slice().to_vec()))
        },
    )
    .unwrap();
}
