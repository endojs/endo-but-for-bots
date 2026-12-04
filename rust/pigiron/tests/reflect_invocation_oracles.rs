//! Native strict Script witnesses for the Reflect invocation registry.
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{admit_guest_compartment, create_reflect_call_compartment, GuestError},
};
use script_oracle::Outcome;

const PROFILE: ScriptProfile = ScriptProfile::ReflectCall;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_reflect_call_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(&mut group, PROFILE, source, expected);
}

#[test]
fn reflect_registry_direct_scripts() {
    use Value::{Bool, Number, Undefined};
    check(
        "
            const a = { x: 7 };
            const f = function (v) {
              return [this === a, v];
            };
            const m = Reflect.apply;
            m(f, a, { 0: 8, length: 1 });
        ",
        Outcome::Array(&[Bool(true), Number(8.0)]),
    );
    check(
        "
            let s = '';
            const a = {
              get length() {
                s += 'l';
                return {
                  valueOf() {
                    s += 'v';
                    return 2.9;
                  },
                };
              },
              get 0() {
                s += '0';
                this[1] = 9;
                return 8;
              },
              get [Symbol.iterator]() {
                throw 1;
              },
            };
            const r = Reflect.apply(
              (a, b) => {
                s += 'c';
                return a + b;
              },
              null,
              a,
            );
            [s, r];
        ",
        Outcome::Array(&[Value::from("lv0c"), Number(17.0)]),
    );
    check(
        "
            const a = Object.create({
              get 0() {
                return this.x;
              },
            });
            a.x = 9;
            a.length = 2;
            Reflect.apply((a, b) => [a, b], null, a);
        ",
        Outcome::Array(&[Number(9.0), Undefined]),
    );
    check(
        "
            let n = 0;
            const a = {
              get length() {
                n++;
                return 0;
              },
            };
            try {
              Reflect.apply(42, null, a);
            } catch (e) {}
            try {
              Reflect.apply(class {}, null, a);
            } catch (e) {}
            n;
        ",
        Outcome::Value(Number(1.0)),
    );
    check(
        "
            let n = 0;
            const a = {
              get length() {
                n++;
                return 0;
              },
            };
            function T() {}
            try {
              Reflect.construct(T, a, undefined);
            } catch (e) {}
            try {
              Reflect.construct(() => {}, a);
            } catch (e) {}
            Reflect.construct(T, a);
            n;
        ",
        Outcome::Value(Number(1.0)),
    );
    check(
        "
            const thrown = {};
            let n = 0;
            const a = {
              length: 2,
              get 0() {
                throw thrown;
              },
              get 1() {
                n++;
              },
            };
            try {
              Reflect.apply(() => n++, null, a);
            } catch (e) {
              [e === thrown, n];
            }
        ",
        Outcome::Array(&[Bool(true), Number(0.0)]),
    );
    check(
        "
            function F(x, y) {
              this.v = [x, y, new.target];
            }
            const B = F.bind(null, 2);
            function T() {}
            const proto = {};
            const a = {
              length: 1,
              get 0() {
                T.prototype = proto;
                return 5;
              },
            };
            const b = Reflect.construct(B, a, T);
            [
              b.v[0],
              b.v[1],
              b.v[2] === T,
              Object.getPrototypeOf(b) === proto,
              Reflect.construct(B, { length: 0 }).v[2] === F,
            ];
        ",
        Outcome::Array(&[Number(2.0), Number(5.0), Bool(true), Bool(true), Bool(true)]),
    );
    check(
        "
            function F() {
              this.target = new.target;
            }
            function G() {}
            const B = G.bind(null);
            const b = Reflect.construct(F, [], B);
            [b.target === B, Object.getPrototypeOf(b) === Object.prototype];
        ",
        Outcome::Array(&[Bool(true), Bool(true)]),
    );
    check(
        "
            class A {
              constructor(x) {
                this.x = x;
                this.t = new.target;
              }
            }
            class B extends A {}
            class C {}
            const b = Reflect.construct(
              B,
              {
                0: 5,
                length: 1,
                get [Symbol.iterator]() {
                  throw 1;
                },
              },
              C,
            );
            [b.x, b.t === C, b instanceof C];
        ",
        Outcome::Array(&[Number(5.0), Bool(true), Bool(true)]),
    );
    check(
        "
            function T() {}
            const x = {};
            const o = Reflect.construct(Object, [x], T);
            const a = Reflect.construct(Array, [3], T);
            [o === x, o instanceof T, Array.isArray(a), a.length, a instanceof T];
        ",
        Outcome::Array(&[Bool(false), Bool(true), Bool(true), Number(3.0), Bool(true)]),
    );
    check(
        "const f = function(a) { return a; }; f[0] = 6; Reflect.apply(a => a, null, f);",
        Outcome::Value(Number(6.0)),
    );
    check(
        "const f = function() { return this; }; [Reflect.apply(f, null, []) === null, Reflect.apply(f, 3, []) === 3];",
        Outcome::Array(&[Bool(true), Bool(true)]),
    );
}

#[test]
fn reflective_list_conversion_propagates_throws_and_preserves_exotic_indices() {
    check(
        "Reflect.apply(() => 0, undefined, 'xy');",
        Outcome::Abrupt(GuestError::TypeError),
    );
    check(
        "Reflect.construct(Array, { length: Symbol() });",
        Outcome::Abrupt(GuestError::TypeError),
    );
    check(
        "Reflect.apply((a,b) => a + b, null, new String('xy'));",
        Outcome::Value(Value::from("xy")),
    );
    check(
        "const view = new Uint8Array([4, 2]); Reflect.construct(Array, view);",
        Outcome::Array(&[Value::Number(4.0), Value::Number(2.0)]),
    );
    check(
        "
            const sentinel = {};
            let ran = false;
            const a = {
              length: {
                valueOf() {
                  throw sentinel;
                },
              },
            };
            try {
              Reflect.apply(
                () => {
                  ran = true;
                },
                null,
                a,
              );
            } catch (e) {
              e === sentinel && !ran;
            }
        ",
        Outcome::Value(Value::Bool(true)),
    );
    check(
        "Reflect.apply(function(){return arguments.length;}, null, {length: -12});",
        Outcome::Value(Value::Number(0.0)),
    );
}

#[test]
fn borrowed_getter_target_and_constructor_keep_their_defining_compartment() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_reflect_call_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(&mut group, PROFILE,
        "var receiver = {}, list = {length: 1}; var child = new Compartment({receiver, list}); true;",
        Outcome::Value(Value::Bool(true)));
    let foreign = "
            var secret = 40;
            ({
              getIndex() {
                return this === list ? secret + 1 : 0;
              },
              target(v) {
                return this === receiver ? secret + v : 0;
              },
              C: function C(v) {
                this.value = secret + v;
                this.t = new.target;
              },
            });
        ";
    let artifact = compile_artifact_for_profile(foreign, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    let source = format!(
        "var foreign = child.evaluate({foreign:?});
         Object.defineProperty(list, '0', {{get: foreign.getIndex}});
         function N() {{}} const B = N.bind(null);
         const instance = Reflect.construct(foreign.C, list, B);
         [Reflect.apply(foreign.target, receiver, list), instance.value, instance.t === B,
          Object.getPrototypeOf(instance) === Object.prototype];"
    );
    script_oracle::check(
        &mut group,
        PROFILE,
        &source,
        Outcome::Array(&[
            Value::Number(81.0),
            Value::Number(81.0),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn reflective_handles_expose_the_frozen_manifest_shapes() {
    check(
        "const keys = Reflect.ownKeys(Reflect);
         function shape(name, length) {
             const fn = Reflect[name];
             const edge = Object.getOwnPropertyDescriptor(Reflect, name);
             const fnKeys = Reflect.ownKeys(fn);
             return fn.name === name && fn.length === length && Object.isFrozen(fn)
                 && fnKeys.length === 2 && fnKeys[0] === 'length' && fnKeys[1] === 'name'
                 && Object.getPrototypeOf(fn) === Object.getPrototypeOf(Reflect.ownKeys)
                 && edge.value === fn && !edge.writable && !edge.enumerable && !edge.configurable;
         }
         keys.length === 4 && keys[0] === 'apply' && keys[1] === 'construct'
             && keys[2] === 'ownKeys' && keys[3] === Symbol.toStringTag
             && shape('apply', 3) && shape('construct', 2)
             && Reflect.apply !== Reflect.construct && typeof Function === 'undefined';",
        Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn native_construction_preserves_brands_and_observable_prototype_order() {
    for (base, arguments, observation) in [
        ("Map", "[[[1, 2]]]", "x.get(1) === 2"),
        ("Set", "[[7]]", "x.has(7)"),
        (
            "Promise",
            "[resolve => resolve(8)]",
            "typeof x.then === 'function'",
        ),
        (
            "AggregateError",
            "[[4], 'msg']",
            "x.errors[0] === 4 && x.message === 'msg'",
        ),
        ("ArrayBuffer", "[3]", "x.byteLength === 3"),
        ("Uint8Array", "[[7, 9]]", "x[1] === 9 && x.length === 2"),
        ("Number", "[42]", "x.valueOf() === 42"),
        ("Boolean", "[true]", "x.valueOf() === true"),
        ("String", "['ab']", "x[0] === 'a' && x.valueOf() === 'ab'"),
        (
            "Compartment",
            "[{answer: 42}]",
            "x.globalThis.answer === 42",
        ),
    ] {
        let source = format!(
            "class Selected extends {base} {{}} const x = Reflect.construct({base}, {arguments}, Selected);
             Object.getPrototypeOf(x) === Selected.prototype && ({observation});"
        );
        check(&source, Outcome::Value(Value::Bool(true)));
    }
    check(
        "const sentinel = {}; let trace = '';
         const T = (function () {}).bind(null);
         Object.defineProperty(T, 'prototype', {get() {trace += 'p'; throw sentinel;}});
         const list = {length: 1, get 0() {trace += 'i'; return () => {trace += 'c';};}};
         try {Reflect.construct(Promise, list, T);} catch (e) {e === sentinel && trace === 'ip';}",
        Outcome::Value(Value::Bool(true)),
    );
    check(
        "function T() {} T.prototype = 42;
         const map = Reflect.construct(Map, [], T);
         Object.getPrototypeOf(map) === Map.prototype && map.size === 0;",
        Outcome::Value(Value::Bool(true)),
    );
}

#[test]
fn inherited_getters_keep_the_original_receiver_and_stop_on_throw() {
    check(
        "
        let trace = '';
        const marker = {};
        class Grandparent {
          get key() {
            trace += this.label;
            if (this === distinct) throw marker;
            return this.label;
          }
        }
        class Parent extends Grandparent {}
        class Child extends Parent {
          read() { return super.key; }
        }
        const child = new Child;
        child.label = 'c';
        const distinct = { label: 'd', key: 'own' };
        const value = child.read();
        let caught = false;
        try { Reflect.apply(child.read, distinct, []); }
        catch (e) { caught = e === marker; }

        const list = Object.create(Object.create({
          get length() { trace += this.label; return 2; },
          get 0() { trace += this === list ? '0' : '!'; throw marker; },
          get 1() { trace += '1'; }
        }));
        list.label = 'l';
        let listCaught = false;
        try { Reflect.apply(() => { trace += 'x'; }, distinct, list); }
        catch (e) { listCaught = e === marker; }
        [value, distinct.key, caught, listCaught, trace];
        ",
        Outcome::Array(&[
            Value::from("c"),
            Value::from("own"),
            Value::Bool(true),
            Value::Bool(true),
            Value::from("cdl0"),
        ]),
    );
}
