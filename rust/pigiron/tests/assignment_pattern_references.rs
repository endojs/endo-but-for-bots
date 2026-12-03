//! Selected assignment references across nested effects and suspended frames.
#![cfg(all(
    feature = "conformance-cli",
    feature = "browser-cli",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        create_assignment_patterns_compartment, create_async_generators_compartment, evaluate,
        DeliveryProgress, Evaluation,
    },
};
use serde_json::{json, Value as Json};

const BUDGET: u64 = 100_000;
const PROFILE: ScriptProfile = ScriptProfile::AssignmentPatterns;
const LINEAGE: &str = "assignment-pattern-references";

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    create_assignment_patterns_compartment(group, 1, &[]).unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn check(group: &mut impl StoreGroup, source: &str) {
    let (progress, result) = evaluate(group, 1, source, BUDGET).unwrap();
    assert!(matches!(
        progress,
        DeliveryProgress::Quiescent { fuel } if fuel.schedule == PROFILE.schedule()
    ));
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}: {source}"
    );
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn park(setup: &str, resume: &str) -> Json {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[setup, resume]);
    check(&mut group, setup);
    publish(group, "parked");
    store.export_checkpoint(LINEAGE).unwrap().to_json()
}

#[test]
fn selected_global_environment_preserves_identity_and_uses_its_current_bindings() {
    let setup = r#"
        globalThis.replaced = 1;
        globalThis.deleted = 2;
        function* selectGlobal() { [replaced = yield 11] = [undefined]; }
        function* selectDeleted() { [deleted = yield 12] = [undefined]; }
        function* selectMissing() { [missing = yield 13] = [undefined]; }
        const globalFrame = selectGlobal();
        const deletedFrame = selectDeleted();
        const missingFrame = selectMissing();
        globalFrame.next().value === 11 && deletedFrame.next().value === 12 &&
            missingFrame.next().value === 13;
    "#;
    let resume = r#"
        let replaced = 3;
        let missing = 4;
        delete globalThis.deleted;
        function throwsReference(frame) {
            try { frame.next(20); } catch (error) { return error instanceof ReferenceError; }
            return false;
        }
        globalFrame.next(21).done && throwsReference(deletedFrame) &&
            throwsReference(missingFrame) && replaced === 21 && globalThis.replaced === 1 &&
            missing === 4 && !Object.prototype.hasOwnProperty.call(globalThis, "deleted");
    "#;
    let image = park(setup, resume);
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let store = MemoryStore::from_checkpoint(checkpoint);
    let mut group = store.begin(Some("parked")).unwrap();
    check(&mut group, resume);
}

#[test]
fn strict_var_pattern_global_write_follows_its_original_profile_after_reopen() {
    let setup = r#"
        Object.defineProperty(globalThis, 'target', {
            value: 0, writable: true, configurable: true
        });
    "#;
    let write = r#"
        const source = {};
        Object.defineProperty(source, 'item', {
            get: function () { delete globalThis.target; return 19; }
        });
        let rejected = false;
        try { var {item: target} = source; }
        catch (error) { rejected = error instanceof ReferenceError; }
        rejected && !Object.prototype.hasOwnProperty.call(globalThis, 'target')
            ? 42 : globalThis.target;
    "#;
    for (profile, expected) in [(ScriptProfile::AsyncGenerators, 19.0), (PROFILE, 42.0)] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        if profile == PROFILE {
            create_assignment_patterns_compartment(&mut group, 1, &[]).unwrap();
        } else {
            create_async_generators_compartment(&mut group, 1, &[]).unwrap();
        }
        for source in [setup, write] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        assert!(matches!(
            evaluate(&mut group, 1, setup, BUDGET).unwrap().1,
            Some(Evaluation::Completed(_))
        ));
        publish(group, "prepared");
        let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
        let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
        let restored = MemoryStore::from_checkpoint(checkpoint);
        let mut group = restored.begin(Some("prepared")).unwrap();
        let (progress, result) = evaluate(&mut group, 1, write, BUDGET).unwrap();
        assert!(matches!(
            progress,
            DeliveryProgress::Quiescent { fuel } if fuel.schedule == profile.schedule()
        ));
        assert!(
            matches!(result, Some(Evaluation::Completed(Value::Number(value))) if value == expected),
            "{profile:?}: {result:?}"
        );
    }
}

#[test]
fn script_lexical_reference_round_trips_in_each_frame_kind() {
    let setup = r#"
        let lexical = "", settled = false;
        let resolve;
        const pending = new Promise(yes => { resolve = yes; });
        async function run() { [lexical = await pending] = [undefined]; }
        async function* runAsyncGenerator() { [lexical = await pending] = [undefined]; }
        function* runGenerator() { [lexical = yield "pause"] = [undefined]; }
        const generator = runGenerator();
        const parked = generator.next().value === "pause";
        run();
        runAsyncGenerator().next().then(() => { settled = true; });
        parked && lexical === "";
    "#;
    let resume = "generator.next('sync').done && lexical === 'sync' && (resolve('async'), true);";
    let verify = "settled && lexical === 'async';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[setup, resume, verify]);
    check(&mut group, setup);
    publish(group, "parked");
    let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let records = image["points"].as_array().unwrap();
    let reference_records = records.iter().filter(|row| {
        let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
        key.windows(b"binding-reference/".len())
            .any(|window| window == b"binding-reference/")
    });
    assert_eq!(
        reference_records
            .inspect(|row| {
                let value = row[1].as_array().unwrap();
                assert_eq!(value.len(), 5);
                assert_eq!(value[4], json!(3));
            })
            .count(),
        3
    );
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let restored = MemoryStore::from_checkpoint(checkpoint);
    let mut group = restored.begin(Some("parked")).unwrap();
    check(&mut group, resume);
    check(&mut group, verify);
}

#[test]
fn transfer_rejects_script_lexical_tag_when_a_nearer_declarative_cell_owns_the_reference() {
    let setup = r#"
        let selected;
        function builder() {
            let selected;
            return function* () { [selected = yield 1] = [undefined]; };
        }
        const machine = builder()();
        machine.next().value === 1;
    "#;
    let resume = "machine.next(3).done && selected === undefined;";
    let mut image = park(setup, resume);
    let reference = image["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| {
            let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
            key.starts_with(b"script-generator-binding-reference/")
        })
        .unwrap();
    let value = reference[1].as_array_mut().unwrap();
    assert_eq!(value.len(), 13);
    assert_eq!(value[4], json!(0));
    value.truncate(5);
    value[4] = json!(3);
    let error = LogicalCheckpoint::from_json(&image, LINEAGE)
        .err()
        .expect("a nearer declarative cell must disqualify a Script lexical reference");
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert_eq!(
        error.diagnostic,
        "selected binding differs from nearest declarative cell"
    );
}

#[test]
fn suspended_private_and_super_writes_keep_original_receiver_and_super_base() {
    let setup = r#"
        let log = '';
        const base = { set x(value) { log += this.label + value; } };
        const changed = { set x(value) { throw value; } };
        class Owner {
            #value = 0;
            *assign(source, box, key) {
                ({ p: box.receiver.#value = yield 'private', q: super[key] = yield 'super' } = source);
            }
            value() { return this.#value; }
        }
        Object.setPrototypeOf(Owner.prototype, base);
        const original = new Owner();
        original.label = 'original';
        const other = new Owner();
        const box = { receiver: original };
        const key = { [Symbol.toPrimitive]() { log += 'k'; return 'x'; } };
        const source = {
            get p() { box.receiver = other; log += 'p'; },
            get q() { Object.setPrototypeOf(Owner.prototype, changed); log += 'q'; },
        };
        const machine = original.assign(source, box, key);
        machine.next().value === 'private' && log === 'p';
    "#;
    let resume = r#"
        machine.next(7).value === 'super' &&
            Owner.prototype.value.call(original) === 7 &&
            Owner.prototype.value.call(other) === 0 && log === 'pq' &&
            machine.next(8).done && log === 'pqkoriginal8';
    "#;
    let image = park(setup, resume);
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let store = MemoryStore::from_checkpoint(checkpoint);
    let mut group = store.begin(Some("parked")).unwrap();
    check(&mut group, resume);
}

#[test]
fn delegated_throw_closes_each_live_pattern_without_writing() {
    let setup = r#"
        let log = "";
        const marker = {};
        const replacement = {};
        const target = { set x(value) { log += "write"; } };
        const delegate = {
            [Symbol.iterator]() { return this; },
            next() { return { value: "pause", done: false }; },
            throw(value) { if (value !== marker) throw 1; log += "t"; throw marker; },
        };
        function cursor(value, label) {
            return {
                [Symbol.iterator]() { return this; },
                next() { return { value, done: false }; },
                get return() { log += label; throw replacement; },
            };
        }
        function* assign() {
            [[target.x = yield* delegate]] = cursor(cursor(undefined, "i"), "o");
        }
        const machine = assign();
        machine.next().value === "pause" && log === "";
    "#;
    let resume = r#"
        let caught;
        try { machine.throw(marker); } catch (error) { caught = error; }
        caught === marker && log === "tio" && machine.next().done;
    "#;
    let image = park(setup, resume);
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let store = MemoryStore::from_checkpoint(checkpoint);
    let mut group = store.begin(Some("parked")).unwrap();
    check(&mut group, resume);
}
