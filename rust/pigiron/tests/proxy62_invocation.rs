//! Guest observations of Proxy Call and Construct.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_proxy_compartment, evaluate, DeliveryProgress},
};
use script_oracle::{check, Outcome};

fn run(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(&mut group, ScriptProfile::Proxy62, source, expected);
}

#[test]
fn call_and_reflect_apply_preserve_receiver_and_capture_through_revocation() {
    run(
        r#"
        function target(a) { return this.value + a; }
        const receiver = {value: 7, proxy: new Proxy(target, {apply: null})};
        const forwarded = receiver.proxy(2);
        let pair;
        const handler = {get apply() {
            pair.revoke();
            return function(t, thisArg, args) {
                if (t !== target || this !== handler || thisArg !== receiver) throw 1;
                if (!Array.isArray(args) || args.length !== 2) throw 2;
                return thisArg.value + args[0] + args[1];
            };
        }};
        pair = Proxy.revocable(target, handler);
        const trapped = Reflect.apply(pair.proxy, receiver, [3, 4]);
        let trace = typeof pair.proxy;
        try {
            Reflect.apply(pair.proxy, receiver, {get length() { trace += '!'; return 0; }});
        } catch (e) {
            if (!(e instanceof TypeError)) throw e;
            trace += 'R';
        }
        [forwarded, trapped, trace];
        "#,
        Outcome::Array(&[
            Value::Number(9.0),
            Value::Number(14.0),
            Value::from("function!R"),
        ]),
    );
}

#[test]
fn construct_forwards_new_target_and_requires_object_result_from_trap() {
    run(
        r#"
        function Build(value) { this.value = value; this.seen = new.target; }
        function Alternate() {}
        const forwarded = new Proxy(Build, {construct: undefined});
        const original = new forwarded(7);
        const alternate = Reflect.construct(forwarded, [9], Alternate);
        const handler = {construct(target, args, newTarget) {
            if (this !== handler || target !== Build || newTarget !== Alternate) throw 1;
            return {value: args[0], seen: newTarget};
        }};
        const trapped = Reflect.construct(new Proxy(Build, handler), [11], Alternate);
        const broken = new Proxy(Build, {construct() { return 1; }});
        let rejected = false;
        try { new broken(); } catch (e) { rejected = e instanceof TypeError; }
        [
            original.value, original.seen === forwarded,
            alternate.value, alternate.seen === Alternate,
            trapped.value, trapped.seen === Alternate,
            rejected
        ];
        "#,
        Outcome::Array(&[
            Value::Number(7.0),
            Value::Bool(true),
            Value::Number(9.0),
            Value::Bool(true),
            Value::Number(11.0),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn realm_and_array_brand_traversals_do_not_select_traps() {
    run(
        r#"
        function Alternate() {}
        let constructed = 0;
        function Guest() { constructed++; }
        const pair = Proxy.revocable(Alternate, {get(target, key) {
            if (key !== 'prototype') throw 1;
            pair.revoke();
            return null;
        }});
        let threw = false;
        try { Reflect.construct(Guest, [], pair.proxy); }
        catch (e) { threw = e instanceof TypeError; }

        const empty = Proxy.revocable([], {get() { throw 2; }});
        const wrapped = new Proxy(empty.proxy, {get() { throw 3; }});
        const isArray = Array.isArray(wrapped);
        empty.revoke();
        let revoked = false;
        try { Array.isArray(wrapped); } catch (e) { revoked = e instanceof TypeError; }
        [constructed, threw, isArray, revoked];
        "#,
        Outcome::Array(&[
            Value::Number(0.0),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn trapless_call_forwarding_shares_the_existing_depth_limit() {
    let source = r#"
        let target = function () { throw 1; };
        for (let i = 0; i < 70; i++) target = new Proxy(target, {});
        target();
    "#;
    let profile = ScriptProfile::Proxy62;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let (progress, _) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
    assert!(matches!(
        progress,
        DeliveryProgress::ResourceExhausted {
            resource: "call-depth",
            ..
        }
    ));
}

// check: PROXY-TRAPS-1, PROXY-REFLECT-1
#[test]
fn bound_and_nested_proxy_calls_allocate_distinct_ordinary_argument_arrays() {
    run(
        r#"
        const receiver = {offset: 30};
        const observed = [];
        function target(a, b) { return this.offset + a + b; }
        function record(args) {
            if (!Array.isArray(args) || Reflect.getPrototypeOf(args) !== Array.prototype)
                throw 'array prototype';
            const first = Object.getOwnPropertyDescriptor(args, '0');
            const length = Object.getOwnPropertyDescriptor(args, 'length');
            if (!first.enumerable || !first.configurable || !first.writable ||
                length.enumerable || length.configurable || !length.writable) throw 'descriptors';
            observed.push(args);
        }
        const innerHandler = {apply(t, r, args) {
            if (t !== target || r !== receiver || this !== innerHandler) throw 'inner';
            record(args);
            return Reflect.apply(t, r, args);
        }};
        const inner = new Proxy(target, innerHandler);
        const bound = inner.bind(receiver, 5);
        const outerHandler = {apply(t, r, args) {
            if (t !== bound || r !== null || this !== outerHandler) throw 'outer';
            record(args);
            return Reflect.apply(t, r, args);
        }};
        const wrapper = new Proxy(bound, outerHandler);
        const list = [7];
        const first = Reflect.apply(wrapper, null, list);
        const second = Reflect.apply(wrapper, null, list);
        const fresh = observed.length === 4 && observed[0] !== list &&
            observed[0] !== observed[1] && observed[0] !== observed[2] &&
            observed[1] !== observed[3] && observed[2] !== observed[3];
        observed[0][0] = 99;
        first === 42 && second === 42 && fresh && list[0] === 7 &&
            observed[1][0] === 5 && observed[1][1] === 7 && observed[2][0] === 7;
        "#,
        Outcome::Value(Value::Bool(true)),
    );
}

// check: PROXY-TRAPS-1, PROXY-REFLECT-1
#[test]
fn bound_proxy_construction_substitutes_only_its_own_new_target() {
    run(
        r#"
        function Base(a, b) { this.sum = a + b; this.ctor = new.target; }
        function Other() {}
        const seen = [];
        const handler = {construct(t, args, n) {
            if (t !== Base || this !== handler) throw 'target';
            seen.push(n, args);
            return Reflect.construct(t, args, n);
        }};
        const inner = new Proxy(Base, handler);
        const bound = inner.bind(null, 8);
        const outer = new Proxy(bound, {});
        const a = new bound(5), b = new outer(5);
        const c = Reflect.construct(outer, [5], Other);
        a.sum === 13 && b.sum === 13 && c.sum === 13 &&
            Reflect.getPrototypeOf(a) === Base.prototype &&
            Reflect.getPrototypeOf(b) === Object.prototype &&
            Reflect.getPrototypeOf(c) === Other.prototype &&
            a.ctor === inner && b.ctor === outer && c.ctor === Other &&
            seen[0] === inner && seen[2] === outer && seen[4] === Other &&
            seen[1] !== seen[3] && seen[3] !== seen[5] && seen[5][0] === 8 && seen[5][1] === 5;
        "#,
        Outcome::Value(Value::Bool(true)),
    );
}

// check: PROXY-REFLECT-1
#[test]
fn reflect_validates_roles_before_lists_and_propagates_the_first_list_exception() {
    run(
        r#"
        let trace = '';
        const marker = {};
        function Target() { trace += 'T'; }
        const handler = {
            get construct() { trace += 'C'; throw 'late'; },
            get apply() { trace += 'A'; throw 'late'; }
        };
        const proxy = new Proxy(Target, handler);
        const list = {
            get length() { trace += 'L'; return 2; },
            get 0() { trace += '0'; throw marker; },
            get 1() { trace += '1'; throw 'late'; }
        };
        function expect(fn, value) {
            try { fn(); } catch (e) { return value === TypeError ? e instanceof TypeError : e === value; }
            return false;
        }
        expect(() => Reflect.construct(proxy, list, undefined), TypeError) &&
            expect(() => Reflect.construct(() => 0, list), TypeError) &&
            expect(() => Reflect.apply({}, null, list), TypeError) && trace === '' &&
            expect(() => Reflect.construct(proxy, list), marker) &&
            expect(() => Reflect.apply(proxy, null, list), marker) && trace === 'L0L0';
        "#,
        Outcome::Value(Value::Bool(true)),
    );
}

// check: PROXY-CLASSIFY-1
#[test]
fn callable_source_rendering_is_stable_through_revocation() {
    run(
        r#"
        const render = Object.getPrototypeOf(() => 1).toString;
        let visits = 0;
        const handler = {get() { visits++; throw 'unexpected property lookup'; }};
        const callable = Proxy.revocable(function keepName() {}, handler);
        const ordinary = Proxy.revocable({}, handler);
        const before = Reflect.apply(render, callable.proxy, []);
        function rejects(receiver) {
            try { Reflect.apply(render, receiver, []); }
            catch (error) { return error instanceof TypeError; }
            return false;
        }
        const failed = rejects(ordinary.proxy);
        callable.revoke(); ordinary.revoke();
        before === 'function () { [native code] }' &&
            Reflect.apply(render, callable.proxy, []) === before &&
            failed && rejects(ordinary.proxy) && visits === 0;
        "#,
        Outcome::Value(Value::Bool(true)),
    );
}

// check: PROXY-CLASSIFY-1, PROXY-TRAPS-1
#[test]
fn native_constructor_fallback_follows_a_sibling_compartment_proxy_new_target() {
    use pigiron::vm::admit_guest_compartment;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::Proxy62;
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    check(
        &mut group,
        profile,
        "var peer = new Compartment({ marker: 31 }); true;",
        Outcome::Value(Value::Bool(true)),
    );
    let body = r#"
        let seen = '';
        function Other() { throw 'unexpected constructor call'; }
        const pair = Proxy.revocable(Other, {get(t, key, r) {
            if (key !== 'prototype' || t !== Other || r !== pair.proxy) throw 'bad Get';
            seen += marker;
            return null;
        }});
        ({ pair, seen: () => seen, proto: Map.prototype });
    "#;
    let artifact = compile_artifact_for_profile(body, profile).unwrap();
    admit_guest_compartment(&mut group, 1, "peer", &artifact).unwrap();
    let source = format!(
        r#"
        const returned = peer.evaluate({body:?});
        const map = Reflect.construct(Map, [[['k', 11]]], returned.pair.proxy);
        returned.pair.revoke();
        let stopped = false;
        try {{ Reflect.construct(Map, [], returned.pair.proxy); }}
        catch (e) {{ stopped = e instanceof TypeError; }}
        Reflect.getPrototypeOf(map) === returned.proto && returned.proto === Map.prototype
            && map.get('k') === 11 && returned.seen() === '31' && stopped;
    "#
    );
    check(
        &mut group,
        profile,
        &source,
        Outcome::Value(Value::Bool(true)),
    );
}
