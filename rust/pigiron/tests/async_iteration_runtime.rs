#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        create_async_iteration_compartment,
        create_optional_chains_and_logical_assignment_compartment, evaluate, run_delivery,
        DeliveryProgress, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::AsyncIteration;
const BUDGET: u64 = 1_000_000;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel.consumed,
        outcome => panic!("unexpected delivery outcome: {outcome:?}"),
    }
}

fn check(group: &mut impl StoreGroup, source: &str) {
    let (_, result) = evaluate(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
}

fn run(source: &str, assertion: &str) -> u64 {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source, assertion]);
    let cost = execute(&mut group, source, BUDGET);
    check(&mut group, assertion);
    cost
}

#[test]
fn genuine_iterator_caches_next_and_delivers_unawaited_value() {
    run(
        r#"
        let log = '', pushed = false, count = 0;
        let payload = Promise.resolve(7);
        const iterator = {
            get next() {
                log += 'n';
                if (this !== iterator) throw 1;
                return function () {
                    if (this !== iterator || arguments.length !== 0) throw 2;
                    log += 's';
                    return count++ === 0 ? {
                        get done() { log += 'd'; return 0; },
                        get value() { log += 'v'; return payload; },
                    } : {
                        get done() { log += 'e'; return true; },
                        get value() { throw 3; },
                    };
                };
            },
            get return() { throw 4; },
        };
        const iterable = {
            get [Symbol.asyncIterator]() {
                if (this !== iterable) throw 5;
                log += 'a';
                return function () {
                    if (this !== iterable || arguments.length !== 0) throw 6;
                    log += 'i';
                    return iterator;
                };
            },
            get [Symbol.iterator]() { throw 9; },
        };
        async function consume() {
            for await (const value of iterable) {
                pushed = value === payload;
                log += 'b';
            }
            log += 'x';
        }
        consume();
        log += 't';
        "#,
        "pushed && log === 'ainstdvbsex';",
    );
}

#[test]
fn nested_close_waits_and_preserves_throw_through_failures() {
    run(
        r#"
        let log = '';
        const outer = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { value: 1 }; },
            return() { log += 'o'; return Promise.reject('replacement'); },
        };
        const inner = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { value: 2 }; },
            return() {
                log += 'i';
                if (this !== inner || arguments.length !== 0) throw 'receiver';
                return {
                    then(resolve) { log += 'p'; resolve(4); },
                };
            },
        };
        async function consume() {
            try {
                for await (const x of outer) {
                    for await (const y of inner) {
                        try { throw 'original'; }
                        finally { log += 'f'; }
                    }
                }
            } catch (e) { log += e; }
        }
        consume();
        "#,
        "log === 'fipooriginal';",
    );
}

#[test]
fn replacement_throw_keeps_unwinding_from_the_same_origin() {
    run(
        r#"
        let log = '';
        const outer = {
            [Symbol.asyncIterator]() { return this; },
            next() { return {value: 1}; },
            return() { log += 'o'; return Promise.reject('ignored'); },
        };
        const inner = {
            [Symbol.asyncIterator]() { return this; },
            next() { return {value: 2}; },
            return() { log += 'i'; return Promise.resolve(0); },
        };
        async function consume() {
            try {
                for await (const x of outer) {
                    for await (const y of inner) return x + y;
                }
            } catch (error) {
                if (error instanceof TypeError) log += 't';
            }
        }
        consume();
        "#,
        "log === 'iot';",
    );
}

#[test]
fn step_throw_does_not_close_and_close_can_replace_return() {
    run(
        r#"
        let log = '';
        const badStep = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { get value() { throw 's'; } }; },
            return() { log += 'unexpected'; return {}; },
        };
        const badClose = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { value: 2 }; },
            return() { return Promise.resolve(11); },
        };
        async function consume() {
            try { for await (const value of badStep) {} }
            catch (e) { log += e; }
            for await (const value of badClose) { return 5; }
        }
        consume().then(
            function () { log += 'unexpected'; },
            function (e) { if (e instanceof TypeError) log += 't'; }
        );
        "#,
        "log === 'st';",
    );
}

#[test]
fn fallback_unwraps_values_without_public_then_and_closes_on_rejection() {
    run(
        r#"
        let log = '', reject;
        let gate = new Promise(function (resolve, fail) { reject = fail; });
        Object.defineProperty(gate, 'then', {
            get: function () { throw 'unexpected public then'; },
        });
        const source = {
            [Symbol.asyncIterator]: null,
            [Symbol.iterator]() { return this; },
            next() { return { done: false, value: gate }; },
            return() { log += 'c'; throw 'ignored'; },
        };
        async function consume() {
            let sum = 0;
            for await (const item of [Promise.resolve(8), 1]) sum += item;
            log += sum;
            try { for await (const item of source) { log += 'unexpected'; } }
            catch (error) { log += error; }
        }
        consume();
        reject('r');
        "#,
        "log === '9cr';",
    );
}

#[test]
fn assignment_head_keeps_raw_target_through_an_awaited_default() {
    run(
        r#"
        let log = '';
        const sink = { set result(v) { log += 'w' + v; } };
        const rawKey = { toString() { log += 'k'; return 'result'; } };
        const source = { get value() { log += 'g'; } };
        function target() { log += 't'; return sink; }
        function fallback() { log += 'a'; return 8; }
        async function consume() {
            for await ({value: target()[rawKey] = await fallback()} of [source]) {
                log += 'b';
            }
        }
        consume();
        "#,
        "log === 'tgakw8b';",
    );
}

#[test]
fn continue_closes_only_the_exited_iterator() {
    run(
        r#"
        let log = '', outerCount = 0, innerCount = 0;
        const outerValues = {
            [Symbol.asyncIterator]() { return this; },
            next() { return outerCount++ === 0 ? {value: 0} : {done: true}; },
            return() { throw 'unexpected'; },
        };
        const innerValues = {
            [Symbol.asyncIterator]() { return this; },
            next() { return {value: ++innerCount}; },
            return() { log += 'c'; return Promise.resolve({}); },
        };
        async function consume() {
            again: for await (const outer of outerValues) {
                inner: for await (const item of innerValues) {
                    log += item;
                    if (item === 1) continue inner;
                    continue again;
                }
            }
            log += 'x';
        }
        consume();
        "#,
        "log === '12cx' && outerCount === 2 && innerCount === 2;",
    );
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[allow(dead_code)]
#[path = "support/cold.rs"]
mod fixtures;

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
mod cold {
    use pigiron::{
        sqlite::SqliteStore,
        store::{NextHead, Publication, ASYNC_ITERATION_FORMAT},
    };

    use super::*;

    const SETUP: &str = r#"
        let releaseStep, releaseClose, log = '';
        let step = new Promise(function (resolve) { releaseStep = resolve; });
        let close = new Promise(function (resolve) { releaseClose = resolve; });
        const iterable = {
            [Symbol.asyncIterator]() { return this; },
            next() { log += 'n'; return step; },
            return() { log += 'r'; return close; },
        };
        async function consume() {
            try {
                for await (const x of [{value: 1}]) {
                    for await (const y of iterable) {
                        log += x.value + y;
                        return 'v';
                    }
                }
            } finally {
                log += 'f';
            }
        }
        consume().then(function (value) { log += value; });
    "#;
    const STEP: &str = "releaseStep({ value: 8 });";
    const CLOSE: &str = "releaseClose({ get done() { throw 'unexpected'; } });";
    const ASSERT_STEP: &str = "log === 'n9r';";
    const ASSERT_CLOSE: &str = "log === 'n9rfv';";

    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: ASYNC_ITERATION_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[],
            ),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn cold_resume_consumes_step_and_close_once_and_rolls_back_one_unit_short() {
        let fixture = fixtures::Fixture::new();
        let path = fixture.path();
        {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(None).unwrap();
            create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
            install(&mut group, &[SETUP, STEP, CLOSE, ASSERT_STEP, ASSERT_CLOSE]);
            execute(&mut group, SETUP, BUDGET);
            publish(group, "step");
        }
        for (before, after, wake, assertion, expected) in [
            ("step", "close", STEP, ASSERT_STEP, 131),
            ("close", "done", CLOSE, ASSERT_CLOSE, 164),
        ] {
            let store = SqliteStore::open(&path).unwrap();
            let mut group = store.begin(Some(before)).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, wake, expected - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            assert_eq!(execute(&mut group, wake, expected), expected);
            check(&mut group, assertion);
            publish(group, after);
        }
    }
}

#[test]
fn exact_iteration_budgets_and_rollback() {
    const ORDINARY: &str = "async function run() { await 1; } run();";
    let cases = [
        (
            "async function run() { for await (const value of { [Symbol.asyncIterator]() { return this; }, next() { return {done: true}; } }) {} } run();",
            139,
        ),
        (
            "async function run() { for await (const value of [1]) {} } run();",
            200,
        ),
        (
            "let ready; let gate = new Promise(function (resolve) { ready = resolve; }); const values = { [Symbol.iterator]() { return this; }, next() { return {value: gate}; } }; async function run() { for await (const value of values) { break; } } run(); ready(5);",
            275,
        ),
        (ORDINARY, 56),
    ];
    for (source, expected) in cases {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, &[source]);
        assert!(matches!(
            run_delivery(&mut group, 1, source, expected - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
        assert_eq!(execute(&mut group, source, expected), expected);
    }

    let predecessor = ScriptProfile::OptionalChainsAndLogicalAssignment;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_optional_chains_and_logical_assignment_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(ORDINARY, predecessor).unwrap();
    install_for_profile(&mut group, 1, &artifact, predecessor).unwrap();
    assert_eq!(execute(&mut group, ORDINARY, 56), 56);
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_rejects_invalid_close_selection_ownership_and_value() {
    use pigiron::store::{
        transfer::LogicalCheckpoint, NextHead, Publication, StoreErrorKind, ASYNC_ITERATION_FORMAT,
    };

    const SOURCE: &str = r#"
        let never = new Promise(function () {});
        const values = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { value: 1 }; },
            return() { return never; },
        };
        async function run() {
            for await (const item of values) return item;
        }
        run();
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SOURCE]);
    execute(&mut group, SOURCE, BUDGET);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "pending".into(),
                format_version: ASYNC_ITERATION_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let image = store.export_checkpoint("test-lineage").unwrap().to_json();
    LogicalCheckpoint::from_json(&image, "test-lineage").unwrap();
    let find = |prefix: &[u8]| {
        image["points"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| {
                let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
                key.starts_with(prefix)
            })
            .unwrap()
    };
    let frame = find(b"script-async-frame/");
    let close = find(b"script-async-iterator-close/");
    let owner = find(b"promise/\x03");
    let invalid = |image| {
        assert_eq!(
            LogicalCheckpoint::from_json(&image, "test-lineage")
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
    };

    for row in [close, owner] {
        let mut missing = image.clone();
        missing["points"].as_array_mut().unwrap().remove(row);
        invalid(missing);
    }
    let mut cleared = image.clone();
    let mut header: Vec<u8> = serde_json::from_value(cleared["points"][frame][1].clone()).unwrap();
    header[36] &= 0x7f;
    cleared["points"][frame][1] = serde_json::json!(header);
    invalid(cleared);

    let mut empty = image.clone();
    let mut pending: Vec<u8> = serde_json::from_value(empty["points"][close][1].clone()).unwrap();
    pending.truncate(10);
    pending[9] = 0;
    empty["points"][close][1] = serde_json::json!(pending);
    invalid(empty);
}
