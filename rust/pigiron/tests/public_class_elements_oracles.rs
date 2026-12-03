//! Native strict-Script witnesses for public class elements.
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_public_class_elements_compartment,
};
use script_oracle::Outcome;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_public_class_elements_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::PublicClassElements,
        source,
        expected,
    );
}

#[test]
fn computed_keys_and_static_effects() {
    check(
        r#"
        let trace = '';
        function key(x) {
          trace += x;
          return x;
        }
        class C {
          [key('a')] = ((trace += 'i'), 4);
          static [key('b')] = ((trace += 's'), new C().a);
          static {
            trace += 'B';
          }
          [key('c')]() {}
        }
        [trace, C.b];
    "#,
        Outcome::Array(&[Value::from("abcsiB"), Value::Number(4.0)]),
    );
}

#[test]
fn instance_descriptors() {
    check(
        r#"
        let calls = 0;
        class B {
          set x(v) {
            calls++;
          }
        }
        class D extends B {
          x = 3;
          empty;
        }
        const d = new D();
        const p = Object.getOwnPropertyDescriptor(d, 'x');
        [
          d.x,
          calls,
          p.writable,
          p.enumerable,
          p.configurable,
          Object.keys(d).join(','),
          d.empty,
        ];
    "#,
        Outcome::Array(&[
            Value::Number(3.0),
            Value::Number(0.0),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::from("x,empty"),
            Value::Undefined,
        ]),
    );
}

#[test]
fn base_initialization_before_formals() {
    check(
        r#"
        let trace = '';
        class B {
          x = ((trace += 'f'), 12);
          constructor(a = ((trace += 'p'), this.x)) {
            trace += 'b';
            this.y = a;
          }
        }
        const b = new B();
        [trace, b.y];
    "#,
        Outcome::Array(&[Value::from("fpb"), Value::Number(12.0)]),
    );
}

#[test]
fn derived_replacement_receiver() {
    check(
        r#"
        const target = {};
        class B {
          constructor() {
            return target;
          }
        }
        class D extends B {
          a = this;
          constructor() {
            const enter = () => super();
            const result = enter();
            this.same = result === this;
          }
        }
        const d = new D();
        [d === target, d.a === target, d.same];
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Bool(true), Value::Bool(true)]),
    );
}

#[test]
fn instance_plan_available_during_static_initialization() {
    check(
        r#"
        let saved;
        class C {
          static {
            saved = new this();
          }
          late = 19;
        }
        [saved.late, saved instanceof C];
    "#,
        Outcome::Array(&[Value::Number(19.0), Value::Bool(true)]),
    );
}

#[test]
fn caught_failed_static_initializer() {
    check(
        r#"
        let saved;
        let skipped = 0;
        try {
          class C {
            x = 11;
            static {
              saved = this;
            }
            static first = 7;
            static stop = (() => {
              throw 3;
            })();
            static later = ++skipped;
          }
        } catch (e) {}
        [
          saved.first,
          new saved().x,
          skipped,
          Object.getOwnPropertyDescriptor(saved, 'stop') === undefined,
        ];
    "#,
        Outcome::Array(&[
            Value::Number(7.0),
            Value::Number(11.0),
            Value::Number(0.0),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn computed_symbol_initializer_name() {
    check(
        r#"
        const k = Symbol('job');
        class C {
          [k] = () => 6;
          static [k] = function () {};
        }
        const v = new C()[k];
        [v.name, C[k].name, v()];
    "#,
        Outcome::Array(&[
            Value::from("[job]"),
            Value::from("[job]"),
            Value::Number(6.0),
        ]),
    );
}

#[test]
fn block_environment_and_lexical_closure() {
    check(
        r#"
        let x = 1;
        class C {
          static {
            var x = 4;
            this.f = () => ++x;
          }
          static {
            let x = 20;
            this.g = () => x;
          }
        }
        [C.f(), C.g(), x, C.f()];
    "#,
        Outcome::Array(&[
            Value::Number(5.0),
            Value::Number(20.0),
            Value::Number(1.0),
            Value::Number(6.0),
        ]),
    );
}

#[test]
fn distinct_class_homes_and_new_target() {
    check(
        r#"
        class B {
          get x() {
            return this.n;
          }
          static get x() {
            return this.n;
          }
        }
        class C extends B {
          n = 5;
          static n = 12;
          read = () => [super.x, new.target];
          static read = () => [super.x, new.target];
        }
        [
          new C().read()[0],
          C.read()[0],
          new C().read()[1] === undefined,
          C.read()[1] === undefined,
        ];
    "#,
        Outcome::Array(&[
            Value::Number(5.0),
            Value::Number(12.0),
            Value::Bool(true),
            Value::Bool(true),
        ]),
    );
}

#[test]
fn keys_in_enclosing_arguments_context() {
    check(
        r#"
        function make(k) {
          return class {
            [arguments[0]] = function () {
              return arguments.length;
            };
          };
        }
        const C = make('m');
        const f = new C().m;
        [f.name, f(1, 2)];
    "#,
        Outcome::Array(&[Value::from("m"), Value::Number(2.0)]),
    );
}

#[test]
fn earlier_effects_of_failed_instance_definition() {
    check(
        r#"
        const receiver = {};
        Object.defineProperty(receiver, 'fixed', { value: 1 });
        let side = 0;
        class B {
          constructor() {
            return receiver;
          }
        }
        class C extends B {
          first = 2;
          fixed = ++side;
          after = ++side;
        }
        let caught;
        try {
          new C();
        } catch (e) {
          caught = e instanceof TypeError;
        }
        [caught, receiver.first, receiver.fixed, side];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Number(2.0),
            Value::Number(1.0),
            Value::Number(1.0),
        ]),
    );
}

#[test]
fn computed_forbidden_static_property() {
    check(
        r#"
        let effects = 0;
        let caught;
        try {
          class C {
            static ['prototype'] = ++effects;
          }
        } catch (e) {
          caught = e instanceof TypeError;
        }
        [caught, effects];
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Number(1.0)]),
    );
}

#[test]
fn script_await_identifier_in_field_rhs() {
    check(
        "let await = 17; class C { x = await; } new C().x;",
        Outcome::Value(Value::Number(17.0)),
    );
}

#[test]
fn field_definition_on_a_frozen_replacement_throws_a_guest_type_error() {
    check(
        "class B { constructor() { return Object.freeze({}); } } class C extends B { field; } new C();",
        Outcome::Abrupt(pigiron::vm::GuestError::TypeError),
    );
}
