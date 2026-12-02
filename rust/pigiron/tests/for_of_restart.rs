#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{fs, path::PathBuf};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, Publication, StoreGroup, ITERATORS_FORMAT},
    vm::{create_iterator_compartment, run_delivery, DeliveryProgress, Endowment},
};

const BUDGET: u64 = 100_000;
const SETUP: &str = r#"
    let release, reject, retained, local;
    let gate = new Promise(function (resolve, fail) {
        release = resolve;
        reject = fail;
    });
    let gets = 0, steps = 0, starts = 0;
    let emit = function (n) { out(new Uint8Array([n])); };
    let iterator = {
        return: function () { emit(99); return {}; }
    };
    Object.defineProperty(iterator, 'next', {
        configurable: true,
        get: function () {
            gets++;
            return function () {
                if (this !== iterator) throw 99;
                steps++;
                return { done: steps > 1, value: 20 };
            };
        }
    });
    let iterable = {};
    iterable[Symbol.iterator] = function () { starts++; return iterator; };

    async function run() {
        try {
            outer: for (const x of iterable) {
                for (const y of [2, 3]) {
                    retained = function () { return x + y; };
                    try {
                        continue outer;
                    } finally {
                        emit(1);
                        try {
                            await gate;
                        } catch (e) {
                            if (!local) throw e;
                            emit(e);
                        }
                        emit(retained());
                    }
                }
            }
            emit(3);
        } catch (e) {
            emit(e);
        }
    }
    run();
    void 0;
"#;
const PREPARE: &str = r#"
    Object.defineProperty(iterator, 'next', {
        value: function () { emit(99); throw 99; }
    });
    iterator.return = function () {
        emit(this === iterator ? 4 : 99);
        return {};
    };
"#;
const FULFILL: &str = "release(0);";
const REJECT: &str = "reject(5);";
const HANDLE_REJECTION: &str = "local = true; reject(5);";
const CHECK_NEXT: &str =
    "emit(starts === 1 && gets === 1 && steps === 2 && retained() === 22 ? 6 : 99);";
const CHECK_CLOSE: &str =
    "emit(starts === 1 && gets === 1 && steps === 1 && retained() === 22 ? 6 : 99);";

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel.consumed,
        outcome => panic!("unexpected delivery outcome: {outcome:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: ITERATORS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
fn cold_resume_keeps_nested_iterators_and_the_pending_transfer() {
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let directory = std::env::temp_dir().join(format!("pigiron-for-of-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let fixture = Fixture(directory);

    for (database, settle, check, output) in [
        ("fulfilled", FULFILL, CHECK_NEXT, &[22, 3, 6][..]),
        ("escaping-rejection", REJECT, CHECK_CLOSE, &[4, 5, 6][..]),
        (
            "handled-rejection",
            HANDLE_REJECTION,
            CHECK_NEXT,
            &[5, 22, 3, 6][..],
        ),
    ] {
        let path = fixture.0.join(format!("{database}.sqlite"));
        let expected_fuel = {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            create_iterator_compartment(
                &mut group,
                1,
                &[Endowment {
                    name: "out".into(),
                    tag: 7,
                }],
            )
            .unwrap();
            let profile = ScriptProfile::Iterators;
            for source in [SETUP, PREPARE, settle, check] {
                let artifact = compile_artifact_for_profile(source, profile).unwrap();
                install_for_profile(&mut group, 1, &artifact, profile).unwrap();
            }
            execute(&mut group, SETUP, BUDGET);
            execute(&mut group, PREPARE, BUDGET);
            publish(group, "pending");

            let head = store.snapshot().unwrap().unwrap();
            let outputs = store.batch(&head, "pending").unwrap().unwrap();
            assert_eq!(outputs.len(), 1);
            assert_eq!(outputs[0].payload, [1]);
            let mut control = store.begin(Some("pending")).unwrap();
            execute(&mut control, settle, BUDGET)
        };

        let reopened = SqliteStore::open(&path).unwrap();
        let mut group = reopened.begin(Some("pending")).unwrap();
        assert!(matches!(
            run_delivery(&mut group, 1, settle, expected_fuel - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert_eq!(execute(&mut group, settle, expected_fuel), expected_fuel);
        execute(&mut group, check, BUDGET);
        publish(group, "settled");

        let head = reopened.snapshot().unwrap().unwrap();
        let outputs = reopened.batch(&head, "settled").unwrap().unwrap();
        let bytes: Vec<_> = outputs
            .into_iter()
            .map(|entry| {
                assert_eq!(entry.tag, 7);
                assert_eq!(entry.payload.len(), 1);
                entry.payload[0]
            })
            .collect();
        assert_eq!(bytes, output);
    }
}
