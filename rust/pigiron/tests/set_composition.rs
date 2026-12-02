#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        create_durable_set_compartment, create_set_composition_compartment, evaluate,
        DeliveryProgress, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::SetComposition;
const BUDGET: u64 = 100_000;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, scripts: &[&str]) {
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn assert_true(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            fuel.consumed
        }
        result => panic!("unexpected completion: {result:?}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_set_composition_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, &[source]);
    assert_true(&mut group, source, BUDGET);
}

#[test]
fn prelude_brand_coercion_and_captured_methods() {
    check(
        r#"
        const receiver = new Set([1]);
        const p = Set.prototype;
        const sentinel = {};
        let trace = '';
        let seen = 0;
        const other = function() {};
        Object.defineProperty(other, 'size', { get() {
                trace += 's';
                receiver.add(2);
                return { [Symbol.toPrimitive](hint) {
                    trace += hint;
                    return Infinity;
                } };
            } });
        Object.defineProperty(other, 'has', { configurable: true, get() {
                trace += 'h';
                return function(key) {
                    if (this !== other || arguments.length !== 1) throw sentinel;
                    trace += key;
                    seen++;
                    return Promise.resolve(false);
                };
            } });
        Object.defineProperty(other, 'keys', { get() {
                trace += 'k';
                Object.defineProperty(other, 'has', { value() { throw sentinel; } });
                return () => { throw sentinel; };
            } });
        let failures = 0;
        try { p.isSubsetOf.call(Object.create(p), other); }
        catch (err) { if (err instanceof TypeError && trace === '') failures++; }
        const ok = receiver.isSubsetOf(other);
        const before = trace;
        for (const size of [undefined, NaN, 'nonnumeric', Symbol()]) {
            try { receiver.union({ size }); }
            catch (err) { if (err instanceof TypeError) failures++; }
        }
        for (const size of [-1, -Infinity]) {
            try { receiver.union({ size }); }
            catch (err) { if (err instanceof RangeError) failures++; }
        }
        const zero = { size: -0.9, has() { throw sentinel; }, keys() { throw sentinel; } };
        const explodes = { get size() { throw sentinel; } };
        try { receiver.isSupersetOf(explodes); }
        catch (err) { if (err === sentinel) failures++; }
        failures === 8 && before === 'snumberhk12' && seen === 2
            && ok && !receiver.isSubsetOf(zero);
        "#,
    );
}

#[test]
fn direct_keys_and_normal_close_have_observable_precedence() {
    check(
        r#"
        const receiver = new Set([1]);
        const sentinel = {};
        let log = '';
        let mode = 0;
        const iterator = {
            get [Symbol.iterator]() { throw 'iterator'; },
            get [Symbol.asyncIterator]() { throw 'asyncIterator'; },
            get next() {
                log += 'N';
                if (mode === 1) return 0;
                return function() {
                    if (this !== iterator || arguments.length !== 0) throw 'bad next';
                    log += 'n';
                    if (mode === 2) throw sentinel;
                    return {
                        get done() {
                            log += 'd';
                            if (mode === 3) throw sentinel;
                            return mode === 4 ? {} : 0;
                        },
                        get value() {
                            log += 'v';
                            if (mode === 5) throw sentinel;
                            return mode === 8 ? undefined : 1;
                        }
                    };
                };
            },
            get return() {
                log += 'R';
                if (mode === 6) throw sentinel;
                if (mode === 7) return 0;
                return function() {
                    if (this !== iterator || arguments.length !== 0) throw 'bad return';
                    log += 'r';
                    if (mode === 8) return false;
                    return {
                        get done() { throw 'close done'; },
                        get value() { throw 'close value'; }
                    };
                };
            }
        };
        const other = {
            size: 0,
            has() { throw 'unexpected has'; },
            keys() {
                if (this !== other || arguments.length !== 0) throw 'bad keys';
                log += 'K';
                return iterator;
            }
        };
        function observe() {
            log = '';
            try {
                const result = mode === 8
                    ? receiver.isSupersetOf(other) : receiver.isDisjointFrom(other);
                return log + result;
            } catch (err) {
                if (err === sentinel) return log + 'sentinel';
                if (err instanceof TypeError) return log + 'type';
                throw err;
            }
        }
        let ok = true;
        for (const expected of [
            'KNndvRrfalse', 'KNtype', 'KNnsentinel', 'KNndsentinel', 'KNndtrue',
            'KNndvsentinel', 'KNndvRsentinel', 'KNndvRtype', 'KNndvRrtype'
        ]) {
            if (observe() !== expected) ok = false;
            mode++;
        }
        ok;
        "#,
    );
}

#[test]
fn reentrant_captures_and_live_traversal_use_the_right_views() {
    check(
        r#"
        function order(set) {
            let text = '';
            Set.prototype.forEach.call(set, key => { text += key; });
            return text;
        }
        const receiver = new Set([1, 2, 3, 4]);
        let inner;
        const outer = receiver.difference({
            size: 4,
            keys() { throw 'outer keys'; },
            has(key) {
                if (key === 1) {
                    receiver.delete(2);
                    receiver.add(5);
                    inner = receiver.difference({
                        size: 4,
                        keys() { throw 'inner keys'; },
                        has(key) {
                            if (key === 1) {
                                receiver.delete(5);
                                receiver.add(2);
                                receiver.clear();
                                receiver.add(6);
                            }
                            return false;
                        }
                    });
                }
                return false;
            }
        });
        receiver.add(7);
        let visited = '';
        const intersection = receiver.intersection({
            size: Infinity,
            keys() { throw 'intersection keys'; },
            has(key) {
                if (visited === '') {
                    receiver.clear();
                    receiver.add(6);
                    receiver.add(8);
                }
                visited += key;
                return {};
            }
        });
        order(outer) === '1234' && order(inner) === '1345'
            && order(intersection) === '68' && visited === '668'
            && order(receiver) === '68';
        "#,
    );
}

#[test]
fn keys_branches_use_sparse_edits_and_capture_at_the_specified_step() {
    check(
        r#"
        function order(set) {
            let keys = [];
            Set.prototype.forEach.call(set, key => { keys.push(key); });
            return keys;
        }
        const receiver = new Set([1, 2, 3]);
        const difference = receiver.difference({
            size: 0,
            has() { throw 'unexpected has'; },
            keys() {
                receiver.delete(1);
                receiver.add(4);
                return [4, 2, 2].values();
            }
        });
        const native = new Map([[-0, 0], [NaN, 0], [undefined, 0]]);
        receiver.add(5);
        const intersection = receiver.intersection(native);
        const key = 'seventeen units!!';
        const symbol = Symbol();
        const member = {};
        const live = new Set([key, 1]);
        const symmetric = live.symmetricDifference({
            size: 0,
            has() { throw 'unexpected has'; },
            keys() {
                let step = 0;
                return { get next() {
                    live.add(symbol);
                    return function() {
                        step++;
                        if (step === 1) return { value: key };
                        if (step === 2) {
                            live.delete(key);
                            return { value: key };
                        }
                        if (step === 3) return { value: member };
                        return { done: true };
                    };
                } };
            }
        });
        const union = live.union(native);
        const k = order(symmetric);
        const values = order(union);
        receiver.clear();
        live.clear();
        symmetric.add('new');
        order(difference).join(',') === '1,3' && intersection.size === 0
            && k.length === 4 && k[0] === 1 && k[1] === symbol && k[2] === key && k[3] === member
            && values.length === 5 && values[0] === 1 && values[1] === symbol
            && 1 / values[2] === Infinity && Number.isNaN(values[3]) && values[4] === undefined
            && union.size === 5 && Object.getPrototypeOf(union) === Set.prototype
            && Object.isExtensible(union) && Reflect.ownKeys(union).length === 0;
        "#,
    );
}

#[test]
fn fuel_exhaustion_rolls_back_the_failed_delivery_and_retry_is_exact() {
    const SEED: &str = "var receiver = new Set([1, 2]); var effects = 0; void 0;";
    const RUN: &str = r#"
        const result = receiver.difference({
            size: 0,
            has() { throw 'unexpected has'; },
            keys() {
                effects++;
                receiver.clear();
                receiver.add(3);
                return [1, 1].values();
            }
        });
        result.size === 1 && result.has(2) && receiver.has(3) && effects === 1;
    "#;
    const ROLLBACK: &str =
        "receiver.size === 2 && receiver.has(1) && receiver.has(2) && effects === 0;";
    fn prepare(group: &mut impl StoreGroup) {
        create_set_composition_compartment(group, 1, &[]).unwrap();
        install(group, PROFILE, &[SEED, RUN, ROLLBACK]);
        assert!(matches!(
            evaluate(group, 1, SEED, BUDGET).unwrap(),
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Undefined))
            )
        ));
    }
    let baseline = MemoryStore::new();
    let mut baseline_group = baseline.begin(None).unwrap();
    prepare(&mut baseline_group);
    let cost = assert_true(&mut baseline_group, RUN, BUDGET);
    let retried = MemoryStore::new();
    let mut group = retried.begin(None).unwrap();
    prepare(&mut group);
    assert!(matches!(
        evaluate(&mut group, 1, RUN, cost - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert_true(&mut group, ROLLBACK, BUDGET);
    assert_eq!(assert_true(&mut group, RUN, cost), cost);
}

#[test]
fn prior_format_does_not_expose_composition_methods() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_durable_set_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        let absent = true;
        for (const name of ['difference', 'intersection', 'isDisjointFrom', 'isSubsetOf',
                            'isSupersetOf', 'symmetricDifference', 'union']) {
            if (typeof Set.prototype[name] !== 'undefined') absent = false;
        }
        absent;
    "#;
    install(&mut group, ScriptProfile::DurableSet, &[source]);
    assert_true(&mut group, source, BUDGET);
}

mod point_reads {
    use super::*;
    use pigiron::store::{
        Change, NextHead, Output, PointKey, Publication, Space, StoreError, StoreErrorKind,
        SET_COMPOSITION_FORMAT,
    };

    struct Observed<G> {
        group: G,
        reads: [usize; 3],
        fail_successor: bool,
        failed: bool,
    }

    impl<G: StoreGroup> StoreGroup for Observed<G> {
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
            self.group.stage(changes, outputs)
        }

        fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
            assert!(!keys.iter().any(|key| {
                key.space == Space::Heap && matches!(key.key.first(), Some(0x18..=0x1a))
            }));
            self.group.read(keys)
        }

        fn read_bounded(
            &mut self,
            key: &PointKey,
            max_bytes: usize,
        ) -> Result<Option<Vec<u8>>, StoreError> {
            if key.space == Space::Heap {
                if let Some(&tag @ 0x18..=0x1a) = key.key.first() {
                    self.reads[usize::from(tag - 0x18)] += 1;
                    if tag == 0x1a && self.fail_successor {
                        return Err(StoreError {
                            kind: StoreErrorKind::Storage,
                            diagnostic: "injected Set successor I/O failure".into(),
                        });
                    }
                }
            }
            self.group.read_bounded(key, max_bytes)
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

    fn head(revision: &str) -> NextHead {
        NextHead {
            revision: revision.into(),
            format_version: SET_COMPOSITION_FORMAT.into(),
            consumer: Vec::new(),
        }
    }

    const SEED: &str = r#"
        var receiver = new Set([1, 2, 3]);
        var tryKeys = {
            size: 0, has() { throw 'unexpected has'; }, keys() { return [1].values(); }
        };
        var tryHas = {
            size: Infinity, has() { return true; }, keys() { throw 'unexpected keys'; }
        };
        var sentinel = {};
        var throwKeys = {
            size: 0, has() { throw 'unexpected has'; },
            keys() { return { next() { throw sentinel; } }; }
        };
        var sealed = 0;
        void 0;
    "#;
    const SUBSET: &str = "!receiver.isSubsetOf(tryKeys);";
    const SUPERSET: &str = "!receiver.isSupersetOf(tryHas);";
    const FIRST_KEY: &str = "!receiver.isDisjointFrom(tryKeys);";
    const FIRST_HAS: &str = "!receiver.isDisjointFrom(tryHas);";
    const FIRST_THROW: &str = "
        let caught = false;
        try { receiver.difference(throwKeys); }
        catch (err) { caught = err === sentinel; }
        caught;
    ";
    const SEAL: &str = "++sealed === 1;";
    const INSPECT: &str = "sealed === 0;";

    fn seed(store: &MemoryStore) {
        let mut group = store.begin(None).unwrap();
        create_set_composition_compartment(&mut group, 1, &[]).unwrap();
        install(
            &mut group,
            PROFILE,
            &[
                SEED,
                SUBSET,
                SUPERSET,
                FIRST_KEY,
                FIRST_HAS,
                FIRST_THROW,
                SEAL,
                INSPECT,
            ],
        );
        assert!(matches!(
            evaluate(&mut group, 1, SEED, BUDGET).unwrap(),
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Undefined))
            )
        ));
        assert!(matches!(
            group.commit(head("ready"), &[]),
            Publication::Committed(_)
        ));
    }

    #[test]
    fn early_decisions_and_first_throw_only_read_selected_points() {
        let store = MemoryStore::new();
        seed(&store);
        let mut observed = Observed {
            group: store.begin(Some("ready")).unwrap(),
            reads: [0; 3],
            fail_successor: false,
            failed: false,
        };
        for source in [SUBSET, SUPERSET, FIRST_THROW] {
            assert_true(&mut observed, source, BUDGET);
            assert_eq!(observed.reads, [0, 0, 0], "{source}");
        }
        assert_true(&mut observed, FIRST_KEY, BUDGET);
        assert_eq!(observed.reads, [1, 0, 0]);
        observed.reads = [0; 3];
        assert_true(&mut observed, FIRST_HAS, BUDGET);
        assert_eq!(observed.reads[..2], [0, 1]);
        assert!(observed.reads[2] > 0);
    }

    #[test]
    fn successor_io_failure_invalidates_the_group_and_its_sealed_prefix() {
        let store = MemoryStore::new();
        seed(&store);
        let mut observed = Observed {
            group: store.begin(Some("ready")).unwrap(),
            reads: [0; 3],
            fail_successor: true,
            failed: false,
        };
        assert_true(&mut observed, SEAL, BUDGET);
        let error = evaluate(&mut observed, 1, FIRST_HAS, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Storage);
        assert_eq!(error.diagnostic, "injected Set successor I/O failure");
        assert_eq!(observed.reads, [0, 0, 1]);
        assert!(observed.failed);
        drop(observed);
        let mut retry = store.begin(Some("ready")).unwrap();
        assert_true(&mut retry, INSPECT, BUDGET);
        assert_true(&mut retry, SEAL, BUDGET);
        assert_true(&mut retry, FIRST_HAS, BUDGET);
        assert!(matches!(
            retry.commit(head("advanced"), &[]),
            Publication::Committed(_)
        ));
    }
}

#[test]
fn additional_composition_debits_match_equivalent_guest_traces() {
    fn measure(setup: &str, operation: &str) -> u64 {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_set_composition_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, PROFILE, &[setup, operation]);
        assert_true(&mut group, setup, BUDGET);
        let (progress, result) = evaluate(&mut group, 1, operation, BUDGET).unwrap();
        assert!(matches!(result, Some(Evaluation::Completed(_))));
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("{progress:?}");
        };
        drop(group);

        let mut group = store.begin(None).unwrap();
        create_set_composition_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, PROFILE, &[setup, operation]);
        assert_true(&mut group, setup, BUDGET);
        assert!(matches!(
            evaluate(&mut group, 1, operation, fuel.consumed - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        assert!(matches!(
            evaluate(&mut group, 1, operation, fuel.consumed).unwrap(),
            (DeliveryProgress::Quiescent { fuel: exact }, Some(Evaluation::Completed(_)))
                if exact.consumed == fuel.consumed && exact.remaining == 0
        ));
        fuel.consumed
    }

    let has = r#"
        var receiver = new Set([Symbol(), 'seventeen units!!']);
        var other = { size: 2, has() { return true; }, keys() { throw 'unexpected keys'; } };
        true;
    "#;
    // Both methods call has twice. Intersection adds A and two E/P/W
    // sequences, with the String's E costing three credits.
    assert_eq!(
        measure(has, "receiver.intersection(other);"),
        measure(has, "receiver.isSubsetOf(other);") + 1 + (1 + 2 + 4) + (3 + 2 + 4)
    );

    let keys = r#"
        var receiver = new Set([1, 2]);
        var other = { size: 0, has() { throw 'unexpected has'; }, keys() { return [1, 1].values(); } };
        true;
    "#;
    // Difference adds C and one D while avoiding W for member 1.
    assert_eq!(
        measure(keys, "receiver.difference(other);") + 4,
        measure(keys, "receiver.union(other);") + 1 + 2
    );

    let changing_keys = r#"
        var key = 'seventeen units!!';
        var receiver = new Set([key, 1]);
        var other = {
            size: 0,
            has() { throw 'unexpected has'; },
            keys() {
                let next = 0;
                return { next() {
                    next++;
                    if (next === 1) return { value: key };
                    if (next === 2) {
                        receiver.delete(key);
                        return { value: key };
                    }
                    return { done: true };
                } };
            }
        };
        true;
    "#;
    // Symmetric difference adds two P and two D events. It moves the
    // String's W from the captured sequence into the append sequence,
    // adding the appended String's S/R.
    assert_eq!(
        measure(changing_keys, "receiver.symmetricDifference(other);"),
        measure(changing_keys, "receiver.union(other);") + 2 * 2 + 2 * 2 + 1 + 2
    );
}

#[test]
fn native_aliases_and_borrowed_dispatch_keep_their_guest_protocol() {
    check(
        r#"
        const p = Set.prototype;
        const receiver = new Set([3, 1, 2]);
        const difference = p.difference.bind(receiver);
        const intersection = p.intersection.bind(receiver);
        const union = p.union.bind(receiver);
        const symmetricDifference = p.symmetricDifference.bind(receiver);
        const disjoint = p.isDisjointFrom.bind(receiver);
        const subset = p.isSubsetOf.bind(receiver);
        const superset = p.isSupersetOf.bind(receiver);
        const alias = difference(receiver).size === 0
            && intersection(receiver).size === 3 && union(receiver).size === 3
            && symmetricDifference(receiver).size === 0 && !disjoint(receiver)
            && subset(receiver) && superset(receiver);
        Object.setPrototypeOf(receiver, null);
        Object.defineProperty(receiver, 'constructor', { get() { throw 'constructor'; } });
        const result = p.union.call(receiver, new Set([1, 4]));
        let order = '';
        result.forEach(key => { order += key; });
        alias && order === '3124' && Object.getPrototypeOf(result) === p;
        "#,
    );
}

#[test]
fn sparse_scratch_exhaustion_bypasses_guest_catch_and_rolls_back() {
    let seed = format!(
        "var prefix = '{}'; var receiver = new Set([1]); var effects = 0; true;",
        "a".repeat(32_768)
    );
    let source = r#"
        try {
            receiver.union({
                size: 0,
                has() { throw 'unexpected has'; },
                keys() {
                    effects++;
                    receiver.add(2);
                    let step = 0;
                    return {
                        next() {
                            if (step === 130) return { done: true };
                            return { value: prefix + step++ };
                        },
                        return() { effects += 100; return {}; }
                    };
                }
            });
        } catch (err) {
            effects += 100;
        }
    "#;
    let inspect = "receiver.size === 1 && receiver.has(1) && effects === 0;";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_set_composition_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, &[&seed, source, inspect]);
    assert_true(&mut group, &seed, BUDGET);
    assert!(matches!(
        evaluate(&mut group, 1, source, 2_000_000).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "set-composition-scratch",
                ..
            },
            None
        )
    ));
    assert_true(&mut group, inspect, BUDGET);
}
