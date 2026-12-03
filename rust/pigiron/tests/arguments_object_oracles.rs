//! Native strict-Script witnesses for unmapped arguments objects.
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::{create_arguments_object_compartment, GuestError},
};
use script_oracle::Outcome;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_arguments_object_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(&mut group, ScriptProfile::ArgumentsObject, source, expected);
}

#[test]
fn arguments_registry_examples() {
    check(
        r#"
        const a = (function () {
          return arguments;
        })(1, undefined, 9);
        const k = Reflect.ownKeys(a);
        [
          a.length,
          k.length,
          k[0],
          k[1],
          k[2],
          k[3],
          k[4],
          k[5] === Symbol.iterator,
          Object.getPrototypeOf(a) === Object.prototype,
          Array.isArray(a),
        ];
    "#,
        Outcome::Array(&[
            Value::Number(3.0),
            Value::Number(6.0),
            Value::from("0"),
            Value::from("1"),
            Value::from("2"),
            Value::from("length"),
            Value::from("callee"),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
        ]),
    );
    check(
        r#"
        const a = (function (x, y) {
          return arguments;
        })(undefined);
        [
          a.length,
          Object.keys(a).join(','),
          Object.getOwnPropertyDescriptor(a, '1') === undefined,
          Object.getOwnPropertyDescriptor(a, '0').enumerable,
          Object.getOwnPropertyDescriptor(a, 'length').enumerable,
        ];
    "#,
        Outcome::Array(&[
            Value::Number(1.0),
            Value::from("0"),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
        ]),
    );
    check(
        r#"
        function f(x = (arguments[1] = 10), y = 20, ...r) {
          x = 11;
          r[0] = 12;
          return [x, y, arguments[0], arguments[1], arguments[2], r[0], arguments.length];
        }
        f(undefined, 7, 8);
    "#,
        Outcome::Array(&[
            Value::Number(11.0),
            Value::Number(7.0),
            Value::Undefined,
            Value::Number(10.0),
            Value::Number(8.0),
            Value::Number(12.0),
            Value::Number(3.0),
        ]),
    );
    check(
        r#"
        function f(x) {
          const a = arguments;
          const get = () => arguments;
          x = 5;
          a[0] = 6;
          return [x, get() === a, () => arguments[0], a];
        }
        const q = f(1);
        const r = f(1);
        [
          q[0],
          q[1],
          q[2](),
          q[3] !== r[3],
          (() =>
            (function () {
              return arguments[0];
            })(9))(),
        ];
    "#,
        Outcome::Array(&[
            Value::Number(5.0),
            Value::Bool(true),
            Value::Number(6.0),
            Value::Bool(true),
            Value::Number(9.0),
        ]),
    );
    check(
        r#"
        const a = (function () {
          return arguments;
        })(1, 2);
        const v = a[Symbol.iterator];
        const i = v.call(a);
        a.length = 0;
        const first = i.next();
        a.length = 2;
        [v === Array.prototype.values, a[0], first.done, i.next().done];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Number(1.0),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
    check(
        r#"
        const a = (function () {
          return arguments;
        })(1, 2);
        const i = a[Symbol.iterator]();
        const first = i.next();
        delete a[1];
        const p = { 1: 8 };
        Object.setPrototypeOf(a, p);
        a[2] = 9;
        a.length = 3;
        [first.value, i.next().value, i.next().value, i.next().done];
    "#,
        Outcome::Array(&[
            Value::Number(1.0),
            Value::Number(8.0),
            Value::Number(9.0),
            Value::Bool(true),
        ]),
    );
    check(
        r#"
        function f() {
          return arguments;
        }
        const a = f();
        const p = Object.getPrototypeOf(f);
        const d = Object.getOwnPropertyDescriptor(a, 'callee');
        const t = d.get;
        const k = Reflect.ownKeys(t);
        [
          t === d.set,
          t === Object.getOwnPropertyDescriptor(p, 'caller').get,
          t === Object.getOwnPropertyDescriptor(p, 'arguments').set,
          Object.getPrototypeOf(t) === p,
          t.length,
          t.name,
          Object.isFrozen(t),
          k.join(','),
          d.enumerable,
          d.configurable,
        ];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Number(0.0),
            Value::from(""),
            Value::Bool(true),
            Value::from("length,name"),
            Value::Bool(false),
            Value::Bool(false),
        ]),
    );
    check(
        r#"
        const a = (function () {
          return arguments;
        })();
        const d = Object.getOwnPropertyDescriptor(a, 'callee');
        Object.defineProperty(a, 'callee', d);
        let n = 0;
        let first;
        try {
          a.callee;
        } catch (e) {
          if (e instanceof TypeError) {
            first = e;
            n++;
          }
        }
        try {
          a.callee = 4;
        } catch (e) {
          if (e instanceof TypeError && e !== first) n++;
        }
        try {
          delete a.callee;
        } catch (e) {
          if (e instanceof TypeError) n++;
        }
        try {
          new d.get();
        } catch (e) {
          if (e instanceof TypeError) n++;
        }
        n;
    "#,
        Outcome::Value(Value::Number(4.0)),
    );
    check(
        r#"
        const a = (function () {
          return arguments;
        })(1);
        const faux = {};
        for (const k of Reflect.ownKeys(a)) {
          Object.defineProperty(faux, k, Object.getOwnPropertyDescriptor(a, k));
        }
        const t = Object.prototype.toString;
        Object.setPrototypeOf(a, null);
        delete a.length;
        delete a[0];
        delete a[Symbol.iterator];
        const s = t.call(a);
        a[Symbol.toStringTag] = 3;
        const n = t.call(a);
        a[Symbol.toStringTag] = '';
        [s, n, t.call(a), t.call(faux)];
    "#,
        Outcome::Array(&[
            Value::from("[object Arguments]"),
            Value::from("[object Arguments]"),
            Value::from("[object ]"),
            Value::from("[object Object]"),
        ]),
    );
}

#[test]
fn compartments_accept_arguments_values_and_share_the_thrower() {
    check(
        "function capture() { return arguments; }
        const a = capture(42);
        const c = new Compartment({a});
        const shared = c.globalThis.a;
        const d = Object.getOwnPropertyDescriptor(shared, 'callee');
        shared === a && shared[0] === 42 &&
            d.get === Object.getOwnPropertyDescriptor(capture(), 'callee').set;",
        Outcome::Value(Value::Bool(true)),
    );
    check(
        "const a = (function() { return arguments; })(41);
        delete a[0]; delete a[Symbol.iterator]; delete a.length; new Compartment(a);",
        Outcome::Abrupt(GuestError::TypeError),
    );
}

#[test]
fn inherited_tag_getter_receives_the_arguments_object_once_and_preserves_throws() {
    check(
        "const a = (function() { return arguments; })();
        let trace = 0;
        const token = {};
        Object.setPrototypeOf(a, {get [Symbol.toStringTag]() {
            if (this !== a) throw 1; trace += 1; throw token;
        }});
        try {Object.prototype.toString.call(a);} catch(e) {e === token && trace === 1;}",
        Outcome::Value(Value::Bool(true)),
    );
}
