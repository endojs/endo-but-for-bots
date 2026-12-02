use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, FOR_IN_FORMAT},
    vm::{create_for_in_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const BUDGET: u64 = 100_000;
const SETUP: &str = r#"
    let releaseTarget, releaseFinally, rejectFinally;
    let targetGate = new Promise(function (resolve) { releaseTarget = resolve; });
    let finallyGate = new Promise(function (resolve, reject) {
        releaseFinally = resolve;
        rejectFinally = reject;
    });
    let proto = Object.create(null);
    proto.p = 1;
    let source = Object.create(proto);
    source.a = 1;
    source.b = 1;
    let selected = {}, targetCalls = 0, closed = 0;
    function out(n) { emit(new Uint8Array([n])); }
    function target() { targetCalls++; out(10); return selected; }
    let iterable = {};
    iterable[Symbol.iterator] = function () {
        return {
            next: function () { return { value: 1, done: false }; },
            return: function () { closed++; out(20); return {}; }
        };
    };
    async function run() {
        try {
            outer: for (target()[await targetGate] in source) {
                let key = selected.key;
                for (let x of iterable) {
                    out(key === 'a' ? 10 + x : key === 'p' ? 11 + x : key === 'b' ? 12 + x : key === 'c' ? 13 + x : 99);
                    try {
                        continue outer;
                    } finally {
                        out(30);
                        await finallyGate;
                        out(40);
                    }
                }
            }
            out(targetCalls === 4 && closed === 4 && selected.key === 'c' ? 50 : 99);
        } catch (error) {
            out(error);
            out(targetCalls === 1 && closed === 1 && selected.key === 'a' ? 51 : 99);
        }
    }
    run();
    void 0;
"#;
const MUTATE: &str = "delete source.b; source.late = 1; proto.b = 1; proto.c = 1;";
const TARGET: &str = "releaseTarget('key');";
const FULFILL: &str = "releaseFinally(0);";
const REJECT: &str = "rejectFinally(7);";
const FULFILLED_OUTPUT: &[u8] = &[
    40, 20, 10, 12, 30, 40, 20, 10, 13, 30, 40, 20, 10, 14, 30, 40, 20, 50,
];
const REJECTED_OUTPUT: &[u8] = &[20, 7, 51];

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, "pigiron-script-work-11");
            fuel
        }
        outcome => panic!("unexpected delivery outcome: {outcome:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: FOR_IN_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn output(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|effect| {
            assert_eq!(effect.tag, 7);
            let [value] = effect.payload[..] else {
                panic!("expected one byte, got {:?}", effect.payload);
            };
            value
        })
        .collect()
}

fn seed(store: &impl Store) {
    let mut group = store.begin(None).unwrap();
    create_for_in_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::ForIn;
    for source in [SETUP, MUTATE, TARGET, FULFILL, REJECT] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    execute(&mut group, SETUP, BUDGET);
    publish(group, "target");
    assert_eq!(output(store, "target"), [10]);
}

fn resume_target(store: &impl Store, exact: Option<u64>) -> u64 {
    let mut group = store.begin(Some("target")).unwrap();
    execute(&mut group, MUTATE, BUDGET);
    let fuel = match exact {
        Some(exact) => retry(&mut group, TARGET, exact),
        None => execute(&mut group, TARGET, BUDGET).consumed,
    };
    publish(group, "finally");
    assert_eq!(output(store, "finally"), [11, 30]);
    fuel
}

fn retry(group: &mut impl StoreGroup, source: &str, exact: u64) -> u64 {
    assert!(matches!(
        run_delivery(group, 1, source, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    let fuel = execute(group, source, exact);
    assert_eq!(fuel.remaining, 0);
    fuel.consumed
}

fn settle(store: &impl Store, source: &str, expected: &[u8], exact: Option<u64>) -> u64 {
    let mut group = store.begin(Some("finally")).unwrap();
    let fuel = match exact {
        Some(exact) => retry(&mut group, source, exact),
        None => execute(&mut group, source, BUDGET).consumed,
    };
    publish(group, "settled");
    assert_eq!(output(store, "settled"), expected);
    fuel
}

#[test]
fn memory_resume_keeps_the_snapshot_and_pending_transfer_through_retry() {
    for (source, expected) in [(FULFILL, FULFILLED_OUTPUT), (REJECT, REJECTED_OUTPUT)] {
        let control = MemoryStore::new();
        seed(&control);
        let target_fuel = resume_target(&control, None);
        let finally_fuel = settle(&control, source, expected, None);

        let tested = MemoryStore::new();
        seed(&tested);
        resume_target(&tested, Some(target_fuel));
        settle(&tested, source, expected, Some(finally_fuel));
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_cold_resumes_match_memory_through_rejection_and_fuel_retry() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let path = std::env::temp_dir().join(format!("pigiron-for-in-restart-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temporary = Directory(path);
    for (index, (source, expected)) in [(FULFILL, FULFILLED_OUTPUT), (REJECT, REJECTED_OUTPUT)]
        .into_iter()
        .enumerate()
    {
        let control = MemoryStore::new();
        seed(&control);
        let target_fuel = resume_target(&control, None);
        let finally_fuel = settle(&control, source, expected, None);

        let path = temporary.0.join(format!("checkpoint-{index}.sqlite"));
        seed(&SqliteStore::open(&path).unwrap());
        resume_target(&SqliteStore::open(&path).unwrap(), Some(target_fuel));
        settle(
            &SqliteStore::open(&path).unwrap(),
            source,
            expected,
            Some(finally_fuel),
        );
    }
}
