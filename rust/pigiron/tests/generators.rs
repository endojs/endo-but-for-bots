//! Synchronous generator semantics, cold suspension, and atomic delivery retry.
#![cfg(feature = "conformance-cli")]
#![forbid(unsafe_code)]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_generators_compartment, evaluate, DeliveryProgress, Endowment, Evaluation,
        FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Generators;
const COMPARTMENT: u64 = 1;
const BUDGET: u64 = 60_000;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    create_generators_compartment(
        group,
        COMPARTMENT,
        &[Endowment {
            name: "emit".into(),
            tag: 3,
        }],
    )
    .unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
}

fn check(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let (state, result) = evaluate(group, COMPARTMENT, source, budget).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
    let DeliveryProgress::Quiescent { fuel } = state else {
        panic!("{state:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn check_script(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[source]);
    check(&mut group, source, BUDGET);
}

#[test]
fn generator_call_instantiates_parameters_before_selecting_the_prototype() {
    check_script(
        r#"
        let counter = 0;
        const sentinel = {};
        function* g(first = (counter++, g.prototype = sentinel)) {
            counter++;
            yield hoisted();
            function hoisted() { return first; }
        }
        const generatorFunction = Object.getPrototypeOf(g);
        const shared = Object.getPrototypeOf(g.prototype);
        const next = shared.next, end = shared.return, raise = shared.throw;
        const original = g.prototype;
        const desc = Object.getOwnPropertyDescriptor(g, 'prototype');
        if (!(desc.writable && !desc.enumerable && !desc.configurable)) throw 'descriptor';
        if (Object.getPrototypeOf(generatorFunction) !== Object.getPrototypeOf(function () {})) throw 'function prototype';
        if (Object.getOwnPropertyNames(original).length !== 0) throw 'default own keys';
        const created = g();
        if (!(counter === 1 && Object.getPrototypeOf(created) === sentinel && created instanceof g)) throw 'call order';
        if (Object.getOwnPropertyNames(created).length !== 0) throw 'generator own keys';
        if (Object.getPrototypeOf(next.call(created, 91)) !== Object.prototype) throw 'result prototype';
        if (counter !== 2) throw 'start body';
        g.prototype = 3;
        const fallback = g(sentinel);
        if (Object.getPrototypeOf(fallback) !== shared) throw 'primitive fallback';
        try { created instanceof g; throw 'instanceof'; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        Object.freeze(fallback);
        const first = end.call(fallback, sentinel);
        const second = end.call(fallback, sentinel);
        if (!(first !== second && first.done && first.value === sentinel && counter === 2)) throw 'return before start';
        const other = g(sentinel);
        try { raise.call(other, sentinel); throw 'throw before start'; } catch (error) {
            if (error !== sentinel) throw error;
        }
        try { next.call(shared); throw 'brand'; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        try { new g(); throw 'constructor'; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        next.call(other).done && next.call(created).done;
    "#,
    );
}

#[test]
fn delegated_methods_preserve_captured_next_and_forward_exact_false_done_result() {
    check_script(
        r#"
        const token = {};
        let nextGets = 0, nextCalls = 0, doneGets = 0, valueGets = 0, closeArgs = -1;
        const opaque = { get done() { doneGets++; return 0; }, get value() { throw 'unread'; } };
        const iterator = {
            get next() {
                nextGets++;
                return function (input) {
                    nextCalls++;
                    if (arguments.length !== 1 || this !== iterator) throw 'next receiver';
                    if (nextCalls === 1) {
                        if (input !== undefined) throw 'first argument';
                        return opaque;
                    }
                    if (input !== token) throw 'next argument';
                    return {done: true, get value() { valueGets++; return token; }};
                };
            },
            return(input) {
                closeArgs = arguments.length;
                if (arguments.length === 1) {
                    if (input !== token) throw 'return argument';
                    return opaque;
                }
                return {};
            }
        };
        const iterable = {[Symbol.iterator]() { return iterator; }};
        function* g() { try { return yield* iterable; } finally { nextCalls += 10; } }
        const active = g();
        if (active.next(99) !== opaque) throw 'first identity';
        Object.defineProperty(iterator, 'next', {value() { throw 'uncached next'; }});
        if (active.return(token) !== opaque) throw 'return identity';
        const result = active.next(token);
        if (!(result.done && result.value === token && nextGets === 1 && nextCalls === 12
            && doneGets === 2 && valueGets === 1 && closeArgs === 1)) throw 'return and resume';
        const missingThrow = {
            [Symbol.iterator]() { return this; },
            next() { return {done: false}; },
            return() { closeArgs = arguments.length; return opaque; }
        };
        const closed = (function* () { yield* missingThrow; })();
        closed.next();
        try { closed.throw(token); throw 'missing throw'; } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        closeArgs === 0 && doneGets === 2 && closed.next().done;
    "#,
    );
}

#[test]
fn cold_resume_retains_pending_return_outer_iterator_and_literal_slot() {
    let setup = r#"
        const sentinel = {};
        let closed = 0;
        const iterable = {
            [Symbol.iterator]() { return this; },
            next() { return {value: 1, done: false}; },
            return() { closed++; return {}; }
        };
        function* g() {
            for (const entry of iterable) {
                try { return sentinel; } finally {
                    const result = { [yield 1]: yield 2 };
                    if (result.answer !== sentinel || entry !== 1) throw 'saved operand';
                    try { yield 3; } catch (error) {
                        if (error !== sentinel) throw 'thrown identity';
                    }
                    yield 4;
                }
            }
        }
        const saved = g();
        const first = saved.next();
        first.done === false && first.value === 1 && closed === 0;
    "#;
    let resume1 = "saved.next('answer').value === 2 && closed === 0;";
    let resume2 = "saved.next(sentinel).value === 3 && closed === 0;";
    let resume3 = "saved.throw(sentinel).value === 4 && closed === 0;";
    let complete =
        "const result = saved.next(); result.done && result.value === sentinel && closed === 1;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[setup, resume1, resume2, resume3, complete]);
    check(&mut group, setup, BUDGET);
    publish(group, "saved");
    for (revision, next, source) in [
        ("saved", "literal-key", resume1),
        ("literal-key", "literal-value", resume2),
        ("literal-value", "local-catch", resume3),
        ("local-catch", "completed", complete),
    ] {
        let mut group = store.begin(Some(revision)).unwrap();
        check(&mut group, source, BUDGET);
        publish(group, next);
    }
}

#[test]
fn generators_interleave_while_executing_receiver_rejects_reentry() {
    check_script(
        r#"
        let generator, caught = 0;
        const inner = (function* () { yield 3; return 7; })();
        const iterable = {
            [Symbol.iterator]() { return this; },
            next() {
                for (const method of ['next', 'return', 'throw']) {
                    try { generator[method](1); } catch (error) {
                        if (error instanceof TypeError) caught++;
                    }
                }
                return inner.next();
            }
        };
        generator = (function* () { return yield* iterable; })();
        const first = generator.next();
        const second = generator.next();
        first.value === 3 && !first.done && second.value === 7 && second.done && caught === 6;
    "#,
    );
}

#[test]
fn fuel_failure_rolls_back_nested_suspensions_and_guest_effects() {
    let setup = r#"
        let step = 0;
        const inner = (function* () { while (true) yield ++step; })();
        const iterable = {
            [Symbol.iterator]() { return this; },
            next() { const result = inner.next(); emit(new Uint8Array([result.value])); return result; }
        };
        const outer = (function* () { yield* iterable; })();
        outer.next().value === 1;
    "#;
    let resume = "outer.next().value === 2 && step === 2;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[setup, resume]);
    check(&mut group, setup, BUDGET);
    publish(group, "saved");

    let mut baseline = store.begin(Some("saved")).unwrap();
    let cost = check(&mut baseline, resume, BUDGET).consumed;
    drop(baseline);
    let mut group = store.begin(Some("saved")).unwrap();
    for budget in 0..cost {
        let result = evaluate(&mut group, COMPARTMENT, resume, budget).unwrap();
        assert!(
            matches!(result, (DeliveryProgress::FuelExhausted { .. }, None)),
            "{budget}: {result:?}"
        );
    }
    assert_eq!(check(&mut group, resume, cost).consumed, cost);
    publish(group, "resumed");

    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "resumed").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].payload, [2]);
}

#[test]
fn injected_return_closes_nested_pattern_iterators_and_propagates_close_failure() {
    check_script(
        r#"
        const original = {}, replacement = {};
        let log = '';
        function values(label, value, failure) {
            return {
                [Symbol.iterator]() { return this; },
                next() { return {done: false, value: value}; },
                return() {
                    log += label;
                    if (failure) throw replacement;
                    return {};
                }
            };
        }
        function* g(fail) {
            const inner = values('i', undefined, fail);
            const outer = values('o', inner, true);
            try {
                try { let [[item = yield 1]] = outer; }
                finally { log += 'f'; yield 2; }
            } catch (error) {
                if (error !== replacement) throw error;
                log += 'c';
                return 3;
            }
        }
        const returning = g(true);
        if (returning.next().value !== 1) throw 'first yield';
        if (returning.return(original).value !== 2 || log !== 'iof') throw 'return route';
        const done = returning.next();
        if (!(done.done && done.value === 3 && log === 'iofc')) throw 'close precedence';

        function* simple() { let [item = yield 1] = values('s', undefined, false); }
        const clean = simple();
        clean.next();
        const returned = clean.return(original);
        returned.done && returned.value === original && log === 'iofcs';
    "#,
    );
}

#[test]
fn provider_failure_after_staging_replacement_aborts_the_generator_delivery() {
    use pigiron::store::{Change, Output, PointKey, StoreError, StoreErrorKind};

    struct DirtyStage<G> {
        group: G,
        wrote_output: bool,
        staged_replacement: bool,
        failed: bool,
    }

    impl<G: StoreGroup> StoreGroup for DirtyStage<G> {
        fn checkpoint_format(&self) -> &str {
            self.group.checkpoint_format()
        }
        fn fail_group(&mut self) {
            self.failed = true;
            self.group.fail_group();
        }
        fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
            self.group.stage_group(changes)
        }
        fn begin_delivery(&mut self) -> Result<(), StoreError> {
            self.group.begin_delivery()
        }
        fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
            self.group.stage(changes, outputs)?;
            self.wrote_output |= !outputs.is_empty();
            if changes.iter().any(|change| {
                matches!(change, Change::Put(key, _)
                if key.key.starts_with(b"script-generator-frame/"))
            }) {
                assert!(self.wrote_output);
                self.staged_replacement = true;
                return Err(StoreError {
                    kind: StoreErrorKind::Storage,
                    diagnostic: "dirty generator capture failure".into(),
                });
            }
            Ok(())
        }
        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            self.group.read(keys)
        }
        fn read_bounded(
            &mut self,
            key: &PointKey,
            limit: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            self.group.read_bounded(key, limit)
        }
        fn finish_delivery(&mut self) -> Result<(), StoreError> {
            self.group.finish_delivery()
        }
        fn discard_delivery(&mut self) -> Result<(), StoreError> {
            self.group.discard_delivery()
        }
        fn discard(self) -> Result<(), StoreError> {
            self.group.discard()
        }
        fn commit(self, next: NextHead, retire: &[String]) -> Publication {
            self.group.commit(next, retire)
        }
    }

    let setup = "
        let changed = 0;
        function* work() {
            try { yield 1; changed++; emit(new Uint8Array([changed])); yield 2; }
            catch (error) { changed += 10; }
            finally { changed += 100; }
        }
        const saved = work();
        saved.next().value === 1;
    ";
    let resume = "
        let caught = false;
        try { if (saved.next().value !== 2) throw 1; }
        catch (error) { caught = true; }
        !caught && changed === 1;
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[setup, resume]);
    check(&mut group, setup, BUDGET);
    publish(group, "saved");

    let mut group = DirtyStage {
        group: store.begin(Some("saved")).unwrap(),
        wrote_output: false,
        staged_replacement: false,
        failed: false,
    };
    assert_eq!(
        evaluate(&mut group, COMPARTMENT, resume, BUDGET)
            .unwrap_err()
            .kind,
        StoreErrorKind::Storage
    );
    assert!(group.wrote_output && group.staged_replacement && group.failed);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "saved");

    let mut group = store.begin(Some("saved")).unwrap();
    check(&mut group, resume, BUDGET);
    publish(group, "retry");
    let outputs = store
        .batch(&store.snapshot().unwrap().unwrap(), "retry")
        .unwrap()
        .unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].payload, [1]);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_reopen_keeps_a_for_in_cursor_spread_builder_and_super_reference() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path = std::env::temp_dir().join(format!("pigiron-generator-state-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let fixture = Fixture(path);
    let database = fixture.0.join("checkpoint.sqlite");
    let setup = "
        const initial = {get x() { return 0; }, set x(number) { this.first = number; }};
        const other = {get x() { return 100; }, set x(number) { this.second = number; }};
        let coercions = 0;
        const key = {toString() { coercions++; return 'x'; }};
        const home = {__proto__: initial, *method() {
            for (const entry in {named: true}) {
                const answer = [...[entry], (super[key] += yield 3)];
                yield answer;
            }
        }};
        const saved = home.method();
        const first = saved.next();
        !first.done && first.value === 3 && coercions === 1;
    ";
    let resume = "
        Object.setPrototypeOf(home, other);
        const result = saved.next(9);
        !result.done && result.value[0] === 'named' && result.value[1] === 9
            && home.first === 9 && home.second === undefined && coercions === 1;
    ";
    let complete = "saved.next().done;";
    {
        let store = SqliteStore::open(&database).unwrap();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[setup, resume, complete]);
        check(&mut group, setup, BUDGET);
        publish(group, "saved");
    }
    {
        let store = SqliteStore::open(&database).unwrap();
        let mut group = store.begin(Some("saved")).unwrap();
        check(&mut group, resume, BUDGET);
        publish(group, "resumed");
    }
    {
        let store = SqliteStore::open(&database).unwrap();
        let mut group = store.begin(Some("resumed")).unwrap();
        check(&mut group, complete, BUDGET);
        publish(group, "completed");
    }
}

#[test]
fn cold_generator_callables_reject_construction_and_keep_own_key_order() {
    use pigiron::vm::GuestError;
    let setup = r#"
        let calls = 0;
        function* declaration(x = ++calls) { yield x; }
        const expression = function* (x = ++calls) { yield x; };
        const home = {*method(x = ++calls) { yield x; }};
        const bound = declaration.bind(null);
        const boundMethod = home.method.bind(home);
        true;
    "#;
    let rejects = [
        "new declaration();",
        "new expression();",
        "new (function* () {})();",
        "new home.method();",
        "new bound();",
        "new boundMethod();",
        "Promise.withResolvers.call(declaration);",
        "Promise.withResolvers.call(boundMethod);",
    ];
    let inspect = r#"
        for (const callable of [declaration, expression, home.method]) {
            const names = Object.getOwnPropertyNames(callable);
            const keys = Reflect.ownKeys(callable);
            if (!(names.length === 3 && names[0] === 'length' && names[1] === 'name'
                && names[2] === 'prototype' && keys.length === 3 && keys[0] === names[0]
                && keys[1] === names[1] && keys[2] === names[2])) throw 'own key order';
        }
        calls === 0;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let sources: Vec<_> = [setup, inspect].into_iter().chain(rejects).collect();
    install(&mut group, &sources);
    check(&mut group, setup, BUDGET);
    publish(group, "saved");
    let mut group = store.begin(Some("saved")).unwrap();

    for source in rejects {
        let (state, result) = evaluate(&mut group, COMPARTMENT, source, BUDGET).unwrap();
        assert!(matches!(state, DeliveryProgress::Quiescent { .. }));
        assert!(
            matches!(result, Some(Evaluation::Abrupt(GuestError::TypeError))),
            "{source}: {result:?}"
        );
    }
    check(&mut group, inspect, BUDGET);
}
