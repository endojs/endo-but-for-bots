use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_iterator_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const PROFILE: ScriptProfile = ScriptProfile::Iterators;
const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";
const BUDGET: u64 = 30_000;

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_iterator_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    for source in std::iter::once(&OUT).chain(sources) {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
    execute(group, OUT, BUDGET);
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel,
        progress => panic!("run {source}: {progress:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "6".into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|output| {
            assert_eq!(output.tag, 7);
            let [byte] = output.payload.as_slice() else {
                panic!("unexpected output payload {:?}", output.payload);
            };
            *byte
        })
        .collect()
}

#[test]
fn intrinsic_statics_use_brand_identity_and_defer_reactions() {
    let source = "
        let p = Promise.resolve(3);
        let empty = Promise.all([]);
        let empty2 = Promise.all([]);
        let first;
        out(Promise.resolve(p) === p && Promise.resolve.length === 1
            && Promise.reject.length === 1 && Promise.all.length === 1 ? 1 : 99);
        empty.then(function (xs) {
            first = xs;
            out(xs.length === 0 && Object.getPrototypeOf(xs) === Array.prototype ? 4 : 99);
        });
        empty2.then(function (xs) { out(xs !== first && xs.length === 0 ? 5 : 99); });
        p.then(out);
        let reason = {};
        Promise.reject(reason).then(undefined, function (x) { out(x === reason ? 6 : 99); });
        out(2);
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "statics");
    assert_eq!(outputs(&store, "statics"), [1, 2, 4, 5, 3, 6]);
}

#[test]
fn last_element_callback_exposes_the_capability_resolve_completion_once() {
    let source = "
        let saved;
        let marker = {};
        let shouldThrow = false;
        function C(executor) {
            executor(function () { if (shouldThrow) throw marker; return marker; },
                function () {});
        }
        C.resolve = function () { return {then: function (cb) { saved = cb; }}; };
        Promise.all.call(C, [17]);
        out(saved(1) === marker && saved(2) === undefined ? 1 : 99);
        shouldThrow = true;
        Promise.all.call(C, [42]);
        try { saved(3); } catch (e) { out(e === marker ? 2 : 99); }
        out(saved(4) === undefined ? 3 : 99);
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "callbacks");
    assert_eq!(outputs(&store, "callbacks"), [1, 2, 3]);
}

#[test]
fn generic_constructor_order_and_resolve_element_idempotence() {
    let source = "
        let element;
        function C(executor) {
            out(executor.length === 2 && executor.name === '' ? 1 : 99);
            let self = this;
            executor(function (x) { self.value = x; out(10); },
                function () { out(99); });
            try { executor(undefined, undefined); }
            catch (e) { out(e instanceof TypeError ? 2 : 99); }
        }
        Object.defineProperty(C, 'resolve', { get: function () {
            out(this === C ? 3 : 99);
            return function (x) {
                out(this === C ? 6 : 99);
                return { then: function (yes) {
                    out(7);
                    element = yes;
                    yes(x);
                    yes(99);
                }};
            };
        }});
        let iterator = { next: function () {
            if (this.done) { out(9); return {done: true}; }
            this.done = true;
            return {value: 13};
        }};
        let iterable = {};
        Object.defineProperty(iterable, Symbol.iterator, { get: function () {
            out(this === iterable ? 4 : 99);
            return function () { out(this === iterable ? 5 : 99); return iterator; };
        }});
        let result = Promise.all.call(C, iterable);
        element(99);
        out(result instanceof C && result.value.length === 1 && result.value[0] === 13
            && element.length === 1 && element.name === '' ? 11 : 99);
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "generic");
    assert_eq!(outputs(&store, "generic"), [1, 2, 3, 4, 5, 6, 7, 9, 10, 11]);
}

#[test]
fn generic_failures_close_only_for_open_per_element_work() {
    let source = "
        let marker = {};
        function C(executor) {
            let self = this;
            executor(function () { out(99); }, function (e) {
                self.reason = e;
                out(e === marker ? 5 : 99);
            });
        }
        let failAt = 0;
        Object.defineProperty(C, 'resolve', { get: function () {
            out(1);
            if (failAt === 1) throw marker;
            return function () { out(3); throw marker; };
        }});
        let iterator = {
            next: function () {
                let item = {};
                Object.defineProperty(item, 'value', { get: function () {
                    if (failAt === 2) throw marker;
                    return 42;
                }});
                return item;
            },
            'return': function () { out(4); throw {}; }
        };
        let iterable = {};
        iterable[Symbol.iterator] = function () { out(2); return iterator; };
        let a = Promise.all.call(C, iterable);
        failAt = 1;
        let b = Promise.all.call(C, iterable);
        failAt = 2;
        let c = Promise.all.call(C, iterable);
        out(a.reason === marker && b.reason === marker && c.reason === marker ? 6 : 99);
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "failures");
    assert_eq!(
        outputs(&store, "failures"),
        [1, 2, 3, 4, 5, 1, 5, 1, 2, 5, 6]
    );
}

#[test]
fn pending_aggregate_reopens_and_preserves_input_order() {
    let setup = "
        let r1;
        let r2;
        let r3;
        let p1 = new Promise(function (yes) { r1 = yes; });
        let p2 = new Promise(function (yes) { r2 = yes; });
        let p3 = new Promise(function (yes) { r3 = yes; });
        Promise.all([p1, p2, p3]).then(function (xs) {
            out(xs[0]); out(xs[1]); out(xs[2]);
        }, function () { out(99); });
        r3(3);
    ";
    let finish = "r2(2); r1(1); out(4);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[setup, finish]);
    execute(&mut group, setup, BUDGET);
    let continuous_fuel = execute(&mut group, finish, BUDGET);
    publish(group, "continuous");
    assert_eq!(outputs(&store, "continuous"), [4, 1, 2, 3]);

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[setup, finish]);
    execute(&mut group, setup, BUDGET);
    publish(group, "pending");
    assert!(outputs(&store, "pending").is_empty());
    #[cfg(feature = "browser-cli")]
    let store = {
        use pigiron::store::{transfer::LogicalCheckpoint, StoreErrorKind};

        let image = store.export_checkpoint("pending-all").unwrap().to_json();
        let mut corrupt = image.clone();
        let points = corrupt["points"].as_array_mut().unwrap();
        let prefix = b"script-promise-all-value/";
        let before = points.len();
        points.retain(|point| {
            let key = point[0][1].as_array().unwrap();
            let matches_filled_slot = key.len() == prefix.len() + 12
                && key
                    .iter()
                    .zip(prefix)
                    .all(|(byte, expected)| byte.as_u64() == Some(u64::from(*expected)))
                && key.last().unwrap().as_u64() == Some(2);
            !matches_filled_slot
        });
        assert_eq!(points.len() + 1, before);
        let checkpoint = LogicalCheckpoint::from_json(&corrupt, "pending-all").unwrap();
        let corrupt_store = MemoryStore::from_checkpoint(checkpoint);
        let mut group = corrupt_store.begin(Some("pending")).unwrap();
        let error = run_delivery(&mut group, 1, finish, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains("aggregate slot"), "{error}");
        assert!(outputs(&corrupt_store, "pending").is_empty());

        let checkpoint = LogicalCheckpoint::from_json(&image, "pending-all").unwrap();
        MemoryStore::from_checkpoint(checkpoint)
    };
    let mut group = store.begin(Some("pending")).unwrap();
    let failed = run_delivery(&mut group, 1, finish, continuous_fuel.consumed - 1).unwrap();
    assert!(matches!(failed, DeliveryProgress::FuelExhausted { .. }));
    assert!(outputs(&store, "pending").is_empty());
    let reopened_fuel = execute(&mut group, finish, BUDGET);
    assert_eq!(continuous_fuel, reopened_fuel);
    publish(group, "reopened");
    assert_eq!(outputs(&store, "reopened"), [4, 1, 2, 3]);
}

#[test]
fn generic_resolve_and_reject_use_constructor_results_and_original_values() {
    let source = "
        let marker = {};
        let result = {};
        function C(executor) {
            executor(undefined, undefined);
            executor(function (x) {
                out(this === undefined && x === marker ? 1 : 99);
            }, function (x) {
                out(this === undefined && x === marker ? 3 : 99);
            });
            return result;
        }
        out(Promise.resolve.call(C, marker) === result ? 2 : 99);
        out(Promise.reject.call(C, marker) === result ? 4 : 99);
        let p = Promise.resolve();
        Object.defineProperty(p, 'constructor', { value: C });
        out(Promise.resolve.call(C, p) === p ? 5 : 99);
        let q = Promise.resolve();
        Object.defineProperty(q, 'constructor', { get: function () { throw marker; } });
        try { Promise.resolve.call(C, q); }
        catch (e) { out(e === marker ? 6 : 99); }
        try { new Promise.all([]); }
        catch (e) { out(e instanceof TypeError ? 7 : 99); }
    ";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    execute(&mut group, source, BUDGET);
    publish(group, "generic-statics");
    assert_eq!(outputs(&store, "generic-statics"), [1, 2, 3, 4, 5, 6, 7]);
}
