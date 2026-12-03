//! Native async generator protocol and iterator composition.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_async_generators_compartment, evaluate, DeliveryProgress, Evaluation},
};

fn run(body: &str, assertion: &str) {
    let profile = ScriptProfile::AsyncGenerators;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_async_generators_compartment(&mut group, 1, &[]).unwrap();
    for source in [body, assertion] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    let (progress, result) = evaluate(&mut group, 1, body, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
    assert!(
        matches!(result, Some(Evaluation::Completed(_))),
        "{result:?}"
    );
    let (_, result) = evaluate(&mut group, 1, assertion, 1_000_000).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
}

#[test]
fn requests_resume_synchronously_before_their_pending_head_settles() {
    run(
        r#"
        let log = '', release;
        const pending = new Promise(resolve => { release = resolve; });
        async function* body(a = (log += 'a')) {
            log += 'b';
            try {
                const got = yield pending;
                log += 'n' + got;
                yield 8;
            } finally {
                log += 'f';
                yield 9;
            }
        }
        const g = body();
        const next = g.next;
        next.call(Object.getPrototypeOf(g), 1).then(undefined, e => { if (e instanceof TypeError) log += 'x'; });
        next.call(g, 'ignored').then(result => { log += result.value; });
        g.next(4).then(result => { log += result.value; });
        g.return('r').then(result => { log += result.value; });
        g.next().then(result => { log += result.value + ':' + result.done; });
        release(7);
        log += 't';
        "#,
        "log === 'abtxn478f9r:true';",
    );
}

#[test]
fn return_drains_pending_wrapper_in_fifo_and_brands_without_throwing() {
    run(
        r#"
        let log = '', resolve, reject;
        const p = new Promise((yes, no) => { resolve = yes; reject = no; });
        async function* never() { log += 'invalid'; }
        const g = never();
        g.return(p).then(undefined, e => { log += e; });
        g.next().then(r => { log += r.done; });
        g.throw('c').then(undefined, e => { log += e; });
        g.return('d').then(r => { log += r.value; });
        g.next.call('', 0).then(undefined, e => { if (e instanceof TypeError) log += 't'; });
        reject('a');
        "#,
        "log === 'tatruecd';",
    );
}

#[test]
fn delegates_genuine_and_adapted_loops_and_unwinds_close() {
    run(
        r#"
        let log = '';
        const opaque = Promise.resolve('opaque');
        const iterator = {
            [Symbol.asyncIterator]() { return this; },
            get next() {
                log += 'n';
                return function (value) {
                    if (arguments.length !== 1 || value !== undefined || this !== iterator) throw 'bad next';
                    return { get done() { log += 'd'; return false; }, get value() { log += 'v'; return opaque; } };
                }
            },
            return() {
                log += arguments.length;
                return Promise.resolve({ done: true });
            }
        };
        async function* body() {
            try {
                yield* iterator;
            } catch (e) {
                if (!(e instanceof TypeError)) throw e;
                yield* [Promise.resolve(5), 6];
            }
            for await (const value of { [Symbol.asyncIterator]() {
                return { next() { return { value: 7, done: false }; }, return() { log += 'k'; return {}; } };
            } }) {
                yield value;
                break;
            }
            return await 8;
        }
        const g = body();
        g.next().then(r => { log += r.value === opaque ? 'y' : 'z'; });
        g.throw('missing').then(r => { log += r.value; });
        g.next().then(r => { log += r.value; });
        g.next().then(r => { log += r.value; });
        g.next().then(r => { log += r.value + ':' + r.done; });
        "#,
        "log === 'ndv0y56k78:true';",
    );
}

#[test]
fn reentrant_requests_append_during_await_and_drain_conversion() {
    run(
        r#"
        let log = '';
        async function* body() { yield {
            get then() {
                log += 'g';
                g.next(7).then(r => { log += r.value; });
                return yes => { log += 'j'; yes('a'); };
            }
        }; return 8; }
        const g = body();
        g.next().then(r => { log += r.value; });
        g.return({
            get then() {
                log += 'd';
                g.throw('t').then(undefined, reason => { log += reason; });
                return yes => yes('b');
            }
        }).then(r => { log += r.value; });
        log += 's';
        "#,
        "log === 'gsjad8bt';",
    );
}

#[test]
fn absent_adapted_throw_closes_and_return_awaits_only_its_contractual_layers() {
    run(
        r#"
        let log = '';
        const token = {};
        const bad = {
            [Symbol.iterator]() { return this; },
            next(arg) {
                if (this !== bad || arguments.length !== 1 || arg !== undefined) throw 'next argument';
                return { get done() { log += 'd'; return false; }, get value() { log += 'v'; return 4; } };
            },
            return() {
                if (this !== bad || arguments.length) throw 'wrong close';
                log += 'c';
                throw token;
            }
        };
        const direct = {
            [Symbol.asyncIterator]() { return this; },
            next() { return { done: false, value: 5 }; },
            return(value) {
                if (arguments.length !== 1 || value !== token) throw 'wrong return';
                log += 'r';
                return { done: true, value: Promise.resolve(6) };
            }
        };
        async function* body() {
            try { yield* bad; } catch (error) { if (error !== token) throw error; }
            yield* direct;
        }
        const g = body();
        g.next().then(r => { log += r.value; });
        g.throw('absent').then(r => { log += r.value; });
        g.return(Promise.resolve(token)).then(r => {
            log += r.done;
            r.value.then(value => { log += value; });
        });
        "#,
        "log === 'dvc45rtrue6';",
    );
}

#[test]
fn async_generator_class_method_keeps_private_receiver_and_home() {
    run(
        r#"
        let log = '';
        class Base { get tag() { return 's'; } }
        class Derived extends Base {
            #private = 'p';
            async *method() {
                yield super.tag;
                const frozen = { [(yield this.#private)]: 'v' };
                return frozen.k;
            }
        }
        const o = new Derived();
        const g = o.method();
        g.next().then(r => { log += r.value; });
        g.next().then(r => { log += r.value; });
        g.next('k').then(r => { log += r.value; });
        "#,
        "log === 'spv';",
    );
}

#[test]
fn iterator_assignment_default_restores_the_home_script_lexical_reference() {
    run(
        r#"
        let selected, witness = '';
        async function* body() {
            for await ([selected = yield 'wait'] of [[]]) {
                witness += selected;
            }
        }
        const g = body();
        g.next().then(r => {
            witness += r.value;
            g.next('x').then(r => { witness += r.done; });
        });
        "#,
        "selected === 'x' && witness === 'waitxtrue';",
    );
}
