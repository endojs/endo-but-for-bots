#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        create_async_iteration_compartment, evaluate, run_delivery, DeliveryProgress, Evaluation,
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

fn execute(group: &mut impl StoreGroup, source: &str) {
    let result = run_delivery(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn check(group: &mut impl StoreGroup, source: &str) {
    let (_, result) = evaluate(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
}

#[test]
fn constructor_lookup_closes_only_incomplete_next_results() {
    const SOURCE: &str = r#"
        let log = '';
        let branded = Promise.resolve(1);
        Object.defineProperty(branded, 'constructor', {
            get: function () { log += 'p'; throw 'reason'; }
        });
        function make(done, badGetter) {
            return {
                [Symbol.iterator]() { return this; },
                next() {
                    log += 'n';
                    return {
                        get done() { log += 'd'; return done; },
                        get value() {
                            log += 'v';
                            if (badGetter) throw 'reason';
                            return branded;
                        },
                    };
                },
                get return() { log += 'r'; throw 'replacement'; },
            };
        }
        function forReturn() {
            return {
                [Symbol.iterator]() { return this; },
                next() { return { value: 1 }; },
                get return() {
                    log += 'c';
                    return function () {
                        log += 'R';
                        return { value: branded };
                    };
                },
            };
        }
        async function consume() {
            try { for await (let v of make(false, false)) { log += '!'; } }
            catch (e) { if (e === 'reason') log += 'a'; }
            try { for await (let v of make(true, false)) { log += '!'; } }
            catch (e) { if (e === 'reason') log += 'b'; }
            try { for await (let v of make(false, true)) { log += '!'; } }
            catch (e) { if (e === 'reason') log += 'g'; }
            try { for await (let v of forReturn()) break; }
            catch (e) { if (e === 'reason') log += 'x'; }
        }
        consume();
        log += 't';
    "#;
    const ASSERT: &str = "log === 'ndvprtandvpbndvgcRpx';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SOURCE, ASSERT]);
    execute(&mut group, SOURCE);
    check(&mut group, ASSERT);
}

#[test]
fn sync_result_getters_run_before_internal_reaction_and_outer_await() {
    const SOURCE: &str = r#"
        let log = '', payload = Promise.resolve(17);
        Object.defineProperty(payload, 'then', {
            get: function () { throw 'public then'; }
        });
        const nextResult = {
            get done() { log += 'd'; return false; },
            get value() { log += 'v'; return payload; },
        };
        const iterator = {
            [Symbol.iterator]() { return this; },
            next() { log += 'n'; return nextResult; },
        };
        async function run() {
            for await (const value of iterator) {
                if (value === 17) log += 'b';
                break;
            }
            log += 'c';
        }
        run();
        Promise.resolve(0).then(function () { log += 'p'; });
        log += 't';
    "#;
    const ASSERT: &str = "log === 'ndvtpbc';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SOURCE, ASSERT]);
    execute(&mut group, SOURCE);
    check(&mut group, ASSERT);
}

#[cfg(feature = "browser-cli")]
#[test]
fn transferred_pending_adaptor_requires_exact_handler_ownership() {
    use pigiron::store::{
        transfer::LogicalCheckpoint, NextHead, Publication, StoreErrorKind, ASYNC_ITERATION_FORMAT,
    };
    use pigiron_promise_codec::{decode_reaction, encode_reaction};
    use pigiron_promise_jobs::{CallableId, ReactionAction};
    use serde_json::{json, Value as Json};

    const SOURCE: &str = r#"
        let log = '', reject;
        const unrelated = { text: 'z' };
        const payload = new Promise(function (resolve, fail) { reject = fail; });
        const iterator = {
            [Symbol.iterator]() { return this; },
            next() { log += 'n'; return { value: payload }; },
            return() { log += 'c'; throw 'ignored'; },
        };
        async function run() {
            try { for await (const value of iterator) log += value; }
            catch (e) { log += e; }
        }
        run();
    "#;
    const WAKE: &str = "reject('r');";
    const ASSERT: &str = "log === 'ncr';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_iteration_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SOURCE, WAKE, ASSERT]);
    execute(&mut group, SOURCE);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "pending".into(),
                format_version: ASYNC_ITERATION_FORMAT.into(),
                consumer: Vec::new()
            },
            &[]
        ),
        Publication::Committed(_)
    ));

    let image = store
        .export_checkpoint("adaptor-lineage")
        .unwrap()
        .to_json();
    LogicalCheckpoint::from_json(&image, "adaptor-lineage").unwrap();
    let key = |row: &Json| -> Vec<u8> { serde_json::from_value(row[0][1].clone()).unwrap() };
    let bytes = |row: &Json| -> Vec<u8> { serde_json::from_value(row[1].clone()).unwrap() };
    let rows = image["points"].as_array().unwrap();
    // A retained adaptor and an unrelated packed string may share a checkpoint.
    let mut large = image.clone();
    let property = rows
        .iter()
        .position(|row| key(row).first() == Some(&2) && bytes(row) == [5, 0, b'z'])
        .unwrap();
    let mut string = vec![5];
    string.resize(1 + 2 * 32768, 0);
    large["points"][property][1] = json!(string);
    LogicalCheckpoint::from_json(&large, "adaptor-lineage").unwrap();
    string.pop();
    large["points"][property][1] = json!(string);
    assert_eq!(
        LogicalCheckpoint::from_json(&large, "adaptor-lineage")
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Corrupt
    );

    let captures: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| key(row).starts_with(b"script-async-from-sync-handler/"))
        .map(|(index, row)| (index, bytes(row)))
        .collect();
    assert_eq!(captures.len(), 2);
    let (fulfill, _) = captures.iter().find(|(_, record)| record[0] == 0).unwrap();
    let (reject, _) = captures.iter().find(|(_, record)| record[0] == 1).unwrap();
    let id = &key(&rows[*fulfill])[b"script-async-from-sync-handler/".len()..];
    let metadata = rows
        .iter()
        .position(|row| key(row) == [&[1][..], id].concat())
        .unwrap();
    assert_eq!(bytes(&rows[metadata]), [0x1e]);
    let owner = rows.iter().position(|row| {
        key(row).starts_with(b"promise/\x03") && decode_reaction(&bytes(row))
            .is_ok_and(|reaction| matches!(reaction.on_fulfilled.action, ReactionAction::Then { handler: Some(CallableId(id)), .. } if id >> 63 == 1))
    }).unwrap();

    let invalid = |edit: &dyn Fn(&mut Vec<Json>)| {
        let mut bad = image.clone();
        edit(bad["points"].as_array_mut().unwrap());
        assert_eq!(
            LogicalCheckpoint::from_json(&bad, "adaptor-lineage")
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
    };
    for index in [*fulfill, *reject, metadata, owner] {
        invalid(&|rows| {
            rows.remove(index);
        });
    }
    for offset in [0, 8, 16, 17, 25, 33, 34] {
        invalid(&|rows| {
            let mut corrupt = bytes(&rows[*fulfill]);
            corrupt[offset] ^= 1;
            rows[*fulfill][1] = json!(corrupt);
        });
    }
    invalid(&|rows| {
        let mut duplicate = decode_reaction(&bytes(&rows[owner])).unwrap();
        duplicate.on_rejected = duplicate.on_fulfilled;
        rows[owner][1] = json!(encode_reaction(duplicate).as_slice());
    });
    invalid(&|rows| {
        let mut invalid = decode_reaction(&bytes(&rows[owner])).unwrap();
        let ReactionAction::Then { handler, .. } = &mut invalid.on_fulfilled.action else {
            panic!()
        };
        *handler = Some(CallableId(1 << 63));
        rows[owner][1] = json!(encode_reaction(invalid).as_slice());
    });
    invalid(&|rows| {
        // The ordinary guest root codec has no spelling for a private handler.
        let value = [&[6][..], id].concat();
        rows.push(json!([[0, b"heap:alias"], value]));
    });

    let imported = MemoryStore::from_checkpoint(
        LogicalCheckpoint::from_json(&image, "adaptor-lineage").unwrap(),
    );
    let mut group = imported.begin(Some("pending")).unwrap();
    execute(&mut group, WAKE);
    check(&mut group, ASSERT);
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "awake".into(),
                format_version: ASYNC_ITERATION_FORMAT.into(),
                consumer: Vec::new()
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let awake = imported
        .export_checkpoint("adaptor-lineage")
        .unwrap()
        .to_json();
    assert!(awake["points"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| !key(row).starts_with(b"script-async-from-sync-handler/")));
}
