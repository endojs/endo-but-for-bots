#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, BINDING_PATTERNS_FORMAT},
    vm::{
        create_binding_pattern_compartment, evaluate, run_delivery, DeliveryProgress, Endowment,
        Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::BindingPatterns;
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn run(source: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    match evaluate(&mut group, 1, source, BUDGET).unwrap().1 {
        Some(Evaluation::Completed(value)) => value,
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn array_patterns_share_iterator_protocol_and_close_innermost_first() {
    assert_eq!(
        run(r#"
            let log = '';
            function sequence(first, label, badValue) {
                let position = 0;
                let iterator = {
                    return: function () { log += label; throw label; }
                };
                Object.defineProperty(iterator, 'next', {
                    get: function () {
                        log += 'N';
                        return function () {
                            log += 'S';
                            if (position++ === 2) return {done: true};
                            let entry = {};
                            Object.defineProperty(entry, 'value', {
                                get: function () {
                                    log += 'V';
                                    if (badValue) throw 'value';
                                    return first;
                                }
                            });
                            return entry;
                        };
                    }
                });
                iterator[Symbol.iterator] = function () { return this; };
                return iterator;
            }
            try { const [] = sequence(1, 'E', false); }
            catch (e) { log += e; }
            try { const [,] = sequence(1, 'L', true); }
            catch (e) { log += e; }
            try { const [a] = sequence(1, 'X', true); }
            catch (e) { log += e; }
            const [,...rest] = sequence(undefined, 'R', false);
            let inner = sequence(undefined, 'I', false);
            function fail() { log += 'D'; throw 'x'; }
            try {
                for (const [x = fail()] of sequence(inner, 'O', false)) log += 'body';
            } catch (e) { log += e; }
            const dense = rest.length === 1 && rest.hasOwnProperty('0') && rest[0] === undefined;
            dense && log === 'NEENSLLNSVvalueNSSVSNSVNSVDIOx';
        "#),
        Value::Bool(true)
    );
}

#[test]
fn object_rest_uses_canonical_exclusions_and_live_own_descriptors() {
    assert_eq!(
        run(r#"
            let log = '';
            let source = {skip: 2};
            Object.defineProperty(source, 'first', {
                enumerable: true,
                get: function () {
                    log += 'g';
                    delete source.deleted;
                    Object.defineProperty(source, 'hidden', {enumerable: false});
                    source.added = 9;
                    return 4;
                }
            });
            source.deleted = 5;
            source.hidden = 6;
            source[Symbol.iterator] = 7;
            Object.defineProperty(source, '__proto__', {
                value: 8, enumerable: true, configurable: true
            });
            let name = {};
            name[Symbol.toPrimitive] = function () { log += 'k'; return 'skip'; };
            const {[name]: skip, [Symbol.iterator]: symbol, ...rest} = source;
            const {'0': first, ...tail} = '\uD83D\uDE00';
            log === 'kg' && skip === 2 && symbol === 7 && rest.first === 4
                && rest.__proto__ === 8 && rest.hasOwnProperty('__proto__')
                && Object.getPrototypeOf(rest) === Object.prototype
                && !rest.hasOwnProperty('skip') && !rest.hasOwnProperty(Symbol.iterator)
                && !rest.hasOwnProperty('deleted') && !rest.hasOwnProperty('hidden')
                && !rest.hasOwnProperty('added') && first === '\uD83D'
                && tail['1'] === '\uDE00' && !tail.hasOwnProperty('length');
        "#),
        Value::Bool(true)
    );
}

#[test]
fn formal_and_catch_patterns_preserve_tdz_scope_and_completion() {
    assert_eq!(
        run(r#"
            let outer = 7;
            function f([x=outer], get=()=>x) {
                var x = 9;
                var outer = 10;
                return [get(), x, f.length, arguments[0].length];
            }
            const g = ({x=1}, [y], ...rest) => [g.length, x, y, rest.length];
            function h([x]) { var x; return x; }
            function named(a = function () {}, [b = function () {}] = []) {
                return a.name === 'a' && b.name === 'b' && named.length === 0;
            }
            function parameterError([x=y, y=1]) { throw 'unreachable'; }
            let log = '';
            try { parameterError([]); }
            catch (e) { if (e instanceof ReferenceError) log += 't'; }
            try { new parameterError([]); }
            catch (e) { if (e instanceof ReferenceError) log += 'c'; }
            function fail() { throw 'new'; }
            try {
                try { throw []; }
                catch ([x=fail()]) { log += x; }
                finally { log += 'f'; }
            } catch ({length}) { log += length; }
            const a = f([]);
            const b = g({}, [2], 3, 4);
            a[0] === 7 && a[1] === 9 && a[2] === 1 && a[3] === 0
                && b[0] === 2 && b[1] === 1 && b[2] === 2 && b[3] === 2
                && h([11]) === 11 && named() && log === 'tcf3';
        "#),
        Value::Bool(true)
    );
}

#[test]
fn resolved_global_var_survives_callback_deleting_its_property() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(&mut group, 1, &[]).unwrap();
    let prepare = r#"
        Object.defineProperty(globalThis, 'target', {
            value: 0, writable: true, configurable: true
        });
        Object.defineProperty(globalThis, 'missing', {
            value: 0, writable: true, configurable: true
        });
    "#;
    let destructure = r#"
        const source = {};
        Object.defineProperty(source, 'item', {
            get: function () { delete globalThis.target; return 19; }
        });
        var {item: target} = source;
        function recreate() { globalThis.missing = 7; return 9; }
        delete globalThis.missing;
        let rejected = false;
        try { var {item: missing = recreate()} = {}; }
        catch (error) { rejected = error instanceof ReferenceError; }
        rejected && globalThis.missing === 7 ? target : -1;
    "#;
    install(&mut group, prepare);
    install(&mut group, destructure);
    assert!(matches!(
        evaluate(&mut group, 1, prepare, BUDGET).unwrap().1,
        Some(Evaluation::Completed(_))
    ));
    assert!(matches!(
        evaluate(&mut group, 1, destructure, BUDGET).unwrap().1,
        Some(Evaluation::Completed(Value::Number(19.0)))
    ));
}

#[test]
fn object_rest_comparison_charges_both_logical_lengths_and_retries_atomically() {
    let key = |width| "x".repeat(width);
    let program = |width| {
        let key = key(width);
        format!(
            "let source = {{'{}': 1}}; let {{'{}': value, ...rest}} = source; \
             emit(new Uint8Array([value])); value;",
            key, key
        )
    };
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 8,
        }],
    )
    .unwrap();
    let short = program(64);
    let long = program(65);
    install(&mut group, &short);
    install(&mut group, &long);
    fn publish(group: impl StoreGroup, revision: &str) {
        assert!(matches!(
            group.commit(
                NextHead {
                    revision: revision.into(),
                    format_version: BINDING_PATTERNS_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    }
    publish(group, "provisioned");
    let cost = |source| {
        let mut group = store.begin(Some("provisioned")).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, source, BUDGET).unwrap()
        else {
            panic!("control did not complete");
        };
        fuel.consumed
    };
    let short_cost = cost(&short);
    let long_cost = cost(&long);
    // One credit each for the literal definition, literal key and key conversion,
    // plus two credits for comparing the candidate and excluded strings.
    assert_eq!(long_cost, short_cost + 5);
    let mut retry = store.begin(Some("provisioned")).unwrap();
    assert!(matches!(
        run_delivery(&mut retry, 1, &long, long_cost - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    assert!(matches!(
        run_delivery(&mut retry, 1, &long, long_cost).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(retry, "retry");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "retry").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, 8);
    assert_eq!(batch[0].payload, [1]);
}

#[test]
fn failed_pattern_close_does_not_publish_guest_cleanup_or_prior_bindings() {
    const PREPARE: &str = r#"
        let width = 0;
        let trace = 0;
        let iterator = {
            next: function () {
                trace++;
                return {value: 42};
            },
            return: function () {
                emit(new Uint8Array([trace]));
                for (let i = 0; i < width; i++) trace++;
                return {};
            }
        };
        iterator[Symbol.iterator] = function () { return this; };
    "#;
    const SHORT: &str = "width = 0; const [value] = iterator; value;";
    const LONG: &str = "width = 200; const [value] = iterator; value;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 8,
        }],
    )
    .unwrap();
    for source in [PREPARE, SHORT, LONG] {
        install(&mut group, source);
    }
    assert!(matches!(
        run_delivery(&mut group, 1, PREPARE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let publish = |group, revision: &str| {
        assert!(matches!(
            StoreGroup::commit(
                group,
                NextHead {
                    revision: revision.into(),
                    format_version: BINDING_PATTERNS_FORMAT.into(),
                    consumer: Vec::new(),
                },
                &[]
            ),
            Publication::Committed(_)
        ));
    };
    publish(group, "provisioned");
    let cost = |source| {
        let mut group = store.begin(Some("provisioned")).unwrap();
        let DeliveryProgress::Quiescent { fuel } =
            run_delivery(&mut group, 1, source, BUDGET).unwrap()
        else {
            panic!("control did not complete");
        };
        fuel.consumed
    };
    let budget_in_close = cost(SHORT) + 50;
    let exact_budget = cost(LONG);
    let mut retry = store.begin(Some("provisioned")).unwrap();
    for budget in [budget_in_close, exact_budget - 1] {
        assert!(matches!(
            run_delivery(&mut retry, 1, LONG, budget).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
    }
    let (progress, result) = evaluate(&mut retry, 1, LONG, exact_budget).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Number(42.0)))
    ));
    publish(retry, "retry");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "retry").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].tag, 8);
    assert_eq!(batch[0].payload, [1]);
}

#[test]
fn non_simple_async_formals_reject_the_result_before_running_the_body() {
    assert_eq!(
        run(r#"
            let trace = '';
            function fail() { trace += 'p'; throw 'parameter'; }
            async function f([x = fail()]) { trace += 'body'; }
            const result = f([]);
            trace === 'p' && result instanceof Promise;
        "#),
        Value::Bool(true)
    );
    // Verify exact rejection identity in a separate delivery with a reaction.
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(&mut group, 1, &[]).unwrap();
    const PREPARE: &str = r#"
        let trace = '';
        const marker = {};
        function fail() { trace += 'p'; throw marker; }
        async function f([x = fail()]) { trace += 'body'; }
        f([]).then(undefined, function (e) { trace += e === marker ? 'match' : 'other'; });
    "#;
    const CHECK: &str = "trace;";
    install(&mut group, PREPARE);
    install(&mut group, CHECK);
    assert!(matches!(
        run_delivery(&mut group, 1, PREPARE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    match evaluate(&mut group, 1, CHECK, BUDGET).unwrap().1 {
        Some(Evaluation::Completed(trace)) => assert_eq!(trace, Value::from("pmatch")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn non_simple_async_resume_keeps_shared_and_separate_variable_cells() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(&mut group, 1, &[]).unwrap();
    const SUSPEND: &str = r#"
        let complete;
        const gate = new Promise(function (resolve) { complete = resolve; });
        let trace = '';
        async function shared([first]) {
            var value = 2;
            var first;
            try { throw []; }
            catch ([late = await gate]) { trace += first + value + late; }
        }
        async function separate([first = 4], read = () => first) {
            var first = 8;
            const [last = await gate] = [];
            trace += read() + first + last;
        }
        shared([1]);
        separate([]);
    "#;
    const SETTLE: &str = "complete(3);";
    const CHECK: &str = "trace;";
    for source in [SUSPEND, SETTLE, CHECK] {
        install(&mut group, source);
    }
    for source in [SUSPEND, SETTLE] {
        assert!(matches!(
            run_delivery(&mut group, 1, source, BUDGET).unwrap(),
            DeliveryProgress::Quiescent { .. }
        ));
    }
    match evaluate(&mut group, 1, CHECK, BUDGET).unwrap().1 {
        Some(Evaluation::Completed(trace)) => assert_eq!(trace, Value::from("615")),
        other => panic!("{other:?}"),
    }
}
