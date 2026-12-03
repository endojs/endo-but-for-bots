//! Guest-observable profile 18 Array method semantics.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, ARRAY_METHODS_FORMAT},
    vm::{create_array_methods_compartment, run_delivery, DeliveryProgress, Endowment},
};

fn check(source: &str, count: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_array_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 18,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::ArrayMethods;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let progress = run_delivery(&mut group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == "pigiron-script-work-18"),
        "{progress:?}"
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "checked".into(),
                format_version: ARRAY_METHODS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "checked").unwrap().unwrap_or_default();
    assert_eq!(batch.len(), 1, "{batch:?}");
    assert_eq!(batch[0].tag, 18);
    assert_eq!(batch[0].payload, vec![1; count]);
}

#[test]
fn is_array_uses_the_brand_without_consulting_poisoned_properties() {
    check(
        r#"
        let gets = 0;
        function poison() { gets++; throw 90; }
        const ordinary = Object.create(Array.prototype);
        for (const key of ['length', 'constructor', Symbol.toStringTag]) {
            Object.defineProperty(ordinary, key, { get: poison });
        }
        const array = [1];
        Object.setPrototypeOf(array, null);
        Object.freeze(array);
        const predicate = Array.isArray;
        emit(new Uint8Array([
            predicate(Array.prototype) && predicate.call(null, array) && predicate([...[]]),
            !predicate(ordinary) && !predicate(new Uint8Array(1)) && gets === 0,
            !predicate(Math) && !predicate('') && !predicate() && !predicate(Symbol.iterator)
        ]));
        "#,
        3,
    );
}

#[test]
fn for_each_visits_live_properties_inside_the_original_length() {
    check(
        r#"
        const each = Array.prototype.forEach;
        let trace = '', lengthReads = 0, identities = true;
        const proto = {};
        Object.defineProperty(proto, '1', { value: undefined });
        const source = { '0': 1, '2': 3 };
        Object.setPrototypeOf(source, proto);
        Object.defineProperty(source, 'length', {
            configurable: true, get() { lengthReads++; return 4.9; }
        });
        each.call(source, function (value, index, object) {
            identities = identities && object === source && this === 7 && arguments.length === 3;
            trace += index + ':' + value + ',';
            if (index === 0) {
                delete source[2];
                source[3] = 4;
                source[4] = 5;
                Object.defineProperty(source, 'length', { value: 1 });
            }
            if (index === 1) Object.setPrototypeOf(source, null);
        }, 7);
        const typed = new Uint8Array([9]);
        Object.setPrototypeOf(typed, { '2': 99 });
        const wrapped = Object.create(typed);
        Object.defineProperty(wrapped, 'length', { value: 3 });
        let masked = '';
        each.call(wrapped, (value, index) => { masked += index + ':' + value; });

        let wrapper, characters = '', wrapperCalls = 0;
        each.call('\uD83D\uDE00\uD800', function (c, i, boxed) {
            if (i === 0) wrapper = boxed;
            if (boxed === wrapper && this === null && typeof boxed === 'object') wrapperCalls++;
            characters += c;
        }, null);
        let sentinel = {}, caught, emptyError = false;
        try { each.call({ length: 9007199254740991, '0': 1 }, () => { throw sentinel; }); }
        catch (e) { caught = e; }
        try { each.call({ length: 0 }, 1); }
        catch (e) { emptyError = e instanceof TypeError; }
        let order;
        try { each.call({ get length() { throw sentinel; } }, 1); }
        catch (e) { order = e; }
        emit(new Uint8Array([
            trace === '0:1,1:undefined,3:4,' && lengthReads === 1 && identities,
            masked === '0:9',
            wrapperCalls === 3 && wrapper.length === 3 && characters === '\uD83D\uDE00\uD800',
            caught === sentinel && emptyError && order === sentinel
        ]));
        "#,
        4,
    );
}

#[test]
fn push_and_pop_keep_big_indexes_strict_sets_and_ordered_partial_effects() {
    check(
        r#"
        const push = Array.prototype.push, pop = Array.prototype.pop;
        const huge = { length: 9007199254740990 };
        const length = push.call(huge, -0);
        const place = 1 / huge['9007199254740990'];
        let overflow = false;
        try { push.call(huge, 99); }
        catch (e) { overflow = e instanceof TypeError; }
        const minusZero = pop.call(huge);
        const maxArray = [];
        maxArray.length = 4294967295;
        let range = false;
        try { push.call(maxArray, 11, 12); }
        catch (e) { range = e instanceof RangeError; }

        const proto = {};
        let trace = '';
        Object.defineProperty(proto, '0', { set(value) { trace += value; } });
        Object.defineProperty(proto, '1', { set(value) { trace += value; throw 77; } });
        const partial = Object.create(proto);
        partial.length = 0;
        let stopped;
        try { push.call(partial, 5, 6, 7); } catch (e) { stopped = e; }

        const nongrowing = { length: 0, '0': 10 };
        Object.preventExtensions(nongrowing);
        let nonextensible = false;
        try { push.call(nongrowing, 8, 9); }
        catch (e) { nonextensible = e instanceof TypeError; }

        const readonly = { '0': 9 };
        Object.defineProperty(readonly, 'length', { value: 1 });
        let failedAfterDelete = false;
        try { pop.call(readonly); } catch (e) { failedAfterDelete = e instanceof TypeError; }
        const locked = { length: 1 };
        Object.defineProperty(locked, '0', { value: 9 });
        let failedDelete = false;
        try { pop.call(locked); } catch (e) { failedDelete = e instanceof TypeError; }

        const receiver = { get length() { return -9; }, set length(value) { trace += 1 / value; } };
        const empty = pop.call(receiver);
        const none = push.call(receiver);
        let failures = 0;
        for (const receiver of [null, undefined, '', Object.freeze([]), Array.prototype]) {
            for (const method of [push, pop]) {
                try { method.call(receiver); } catch (e) { if (e instanceof TypeError) failures++; }
            }
        }
        const typed = new Uint8Array([22]);
        let conversions = 0, typedErrors = 0;
        try { push.call(typed, { valueOf() { conversions++; return 3; } }); }
        catch (e) { if (e instanceof TypeError) typedErrors++; }
        try { pop.call(typed); } catch (e) { if (e instanceof TypeError) typedErrors++; }
        emit(new Uint8Array([
            length === 9007199254740991 && place === -Infinity && overflow
                && !('9007199254740991' in huge) && !('9007199254740990' in huge)
                && 1 / minusZero === -Infinity && huge.length === 9007199254740990,
            range && maxArray.length === 4294967295 && maxArray['4294967295'] === 11
                && maxArray['4294967296'] === 12,
            trace === '56InfinityInfinity' && stopped === 77 && !(2 in partial) && partial.length === 0,
            nonextensible && nongrowing[0] === 8 && !('1' in nongrowing) && nongrowing.length === 0,
            failedAfterDelete && !(0 in readonly) && readonly.length === 1,
            failedDelete && locked[0] === 9 && locked.length === 1,
            empty === undefined && none === 0 && failures === 10,
            typedErrors === 2 && conversions === 1 && typed[0] === 22
        ]));
        "#,
        8,
    );
}

#[test]
fn pop_rechecks_current_array_length_after_a_getter_grows_it() {
    check(
        r#"
        const pop = Array.prototype.pop;
        const array = new Array(3);
        Object.defineProperty(array, '2', {
            configurable: true, get() {
                Object.defineProperty(array, '5', { value: 60 });
                array[7] = 80;
                return 22;
            }
        });
        let failed = false;
        try { pop.call(array); } catch (e) { failed = e instanceof TypeError; }
        const prototype = { get '2'() { return this.marker; } };
        const sparse = new Array(3);
        const marker = {};
        sparse.marker = marker;
        Object.setPrototypeOf(sparse, prototype);
        const inherited = pop.call(sparse);
        emit(new Uint8Array([
            failed && array.length === 6 && !(2 in array) && array[5] === 60 && !(7 in array),
            inherited === marker && sparse.length === 2 && (2 in sparse) && (2 in prototype)
        ]));
        "#,
        2,
    );
}

#[test]
fn finite_nested_callbacks_reach_the_logical_call_depth() {
    check(
        r#"
        const one = [1];
        let visits = 0;
        function visit(value) {
            visits += value;
            if (visits < 32) one.forEach(visit);
        }
        one.forEach(visit);
        emit(new Uint8Array([visits === 32]));
        "#,
        1,
    );
}

#[test]
fn finite_nested_accessors_and_coercion_reach_the_logical_call_depth() {
    check(
        r#"
        const objects = [];
        for (let i = 0; i < 64; i++) {
            const previous = i ? objects[i - 1] : null;
            objects.push({
                get total() { return previous ? previous.total + 1 : 1; },
                set count(value) {
                    if (previous) previous.count = value + 1;
                    else total = value;
                },
                valueOf() { return previous ? +previous + 1 : 1; },
            });
        }
        let total = 0;
        objects[63].count = 1;
        emit(new Uint8Array([
            objects[63].total === 64,
            total === 64,
            +objects[63] === 64,
        ]));
        "#,
        3,
    );
}
