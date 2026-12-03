//! Native strict-Script witnesses for optional chains and logical member assignments.
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_optional_chains_and_logical_assignment_compartment,
};
use script_oracle::Outcome;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_optional_chains_and_logical_assignment_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::OptionalChainsAndLogicalAssignment,
        source,
        expected,
    );
}

#[test]
fn decimal_lookahead_and_falsy_receiver() {
    check(
        r#"
        const a = true;
        [a?.3:4, (0)?.toString(), false?.valueOf(), ''?.length];
    "#,
        Outcome::Array(&[
            Value::Number(0.3),
            Value::String("0".encode_utf16().collect()),
            Value::Bool(false),
            Value::Number(0.0),
        ]),
    );
}

#[test]
fn contiguous_skip_and_grouped_call() {
    check(
        r#"
        let s = '';
        const n = null;
        const x = n?.[(s += 'k', 'm')](s += 'a').p;
        try { (n?.m)(s += 'b');
        } catch (e) { s += e instanceof TypeError ? 't' : 'f';
        } [x,s];
    "#,
        Outcome::Array(&[
            Value::Undefined,
            Value::String("bt".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn receiver_single_getter_and_ordinary_call_failure() {
    check(
        r#"
        let s = '';
        const o = { get m() { s += 'g';
        return function (x) { return this === o && x;
        };
        }, bad: 0 };
        const a = (o?.m)?.(...[3]);
        try { o.bad?.(s += 'a');
        } catch (e) { s += e instanceof TypeError ? 't' : 'f';
        } [a,s];
    "#,
        Outcome::Array(&[
            Value::Number(3.0),
            Value::String("gat".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn grouped_tag_and_template_identity() {
    check(
        r#"
        let first;
        const o = { t(strings, x) { const prior = first;
        first = strings;
        return this === o && (!prior || prior === strings) && x;
        } };
        function f(x) { return (o?.t)`a${x}`;
        } [f(1),f(2)];
    "#,
        Outcome::Array(&[Value::Number(1.0), Value::Number(2.0)]),
    );
}

#[test]
fn delete_reference_without_terminal_get() {
    check(
        r#"
        let s = '';
        const o = { get x() { s += 'g';
        } };
        const a = delete (o?.x);
        const b = delete (null?.[(s += 'k', 'x')]);
        const c = delete o?.x?.();
        [a,b,c,s,Object.getOwnPropertyDescriptor(o,'x') !== undefined];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::String("".encode_utf16().collect()),
            Value::Bool(false),
        ]),
    );
}

#[test]
fn private_call_brand_error_before_argument() {
    check(
        r#"
        let s = '';
        class C { #m(x) { return this.#v + x;
        } #v = 2;
        f(o) { return (o?.#m)?.((s += 'a', 3));
        } } const c = new C();
        const a = c.f(c), b = c.f(null);
        try { c.f({});
        } catch (e) { s += e instanceof TypeError ? 't' : 'f';
        } [a,b,s];
    "#,
        Outcome::Array(&[
            Value::Number(5.0),
            Value::Undefined,
            Value::String("at".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn canonical_symbol_property_and_single_conversion() {
    check(
        r#"
        let s = '';
        const p = Symbol('p');
        const key = { [Symbol.toPrimitive]() { s += 'k';
        return p;
        } };
        const a = { get [p]() { s += 'g';
        return 0;
        }, set [p](v) { s += v;
        } };
        const v = (a[(s += 'e', key)] ||= (s += 'r', 'w'));
        [v,s];
    "#,
        Outcome::Array(&[
            Value::String("w".encode_utf16().collect()),
            Value::String("ekgrw".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn null_receiver_before_key_conversion() {
    check(
        r#"
        let s = '';
        const key = { toString() { s += 'k';
        return 'p';
        } };
        try { null[(s += 'e',key)] ??= (s += 'r',1);
        } catch (e) { s += e instanceof TypeError ? 't' : 'f';
        } s;
    "#,
        Outcome::Value(Value::String("et".encode_utf16().collect())),
    );
}

#[test]
fn different_super_base_changed_during_key_and_rhs() {
    check(
        r#"
        let s = '';
        const a = { get x() { return 9;
        }, set x(v) { s += 'a';
        } };
        const b = { get x() { s += this.id;
        return null;
        }, set x(v) { s += this.id + v;
        } };
        const o = { id: 'o', f() { return super[(Object.setPrototypeOf(o,b), { toString() { s += 'k';
        return 'x';
        } })] ??= (Object.setPrototypeOf(o,a), s += 'r', 7);
        } };
        Object.setPrototypeOf(o,a);
        [o.f(),s];
    "#,
        Outcome::Array(&[
            Value::Number(7.0),
            Value::String("koro7".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn private_accessor_write_and_method_short_circuit() {
    check(
        r#"
        class C { #v = null;
        get #p() { return this.#v;
        } set #p(x) { this.#v = x;
        } #m() {} f() { const a = this.#p ??= 2, b = this.#p &&= 3, c = this.#m ||= 0;
        let err;
        try { this.#m &&= 9;
        } catch (e) { err = e instanceof TypeError;
        } return [a,b,c === this.#m,err,this.#v];
        } } new C().f();
    "#,
        Outcome::Array(&[
            Value::Number(2.0),
            Value::Number(3.0),
            Value::Bool(true),
            Value::Bool(true),
            Value::Number(3.0),
        ]),
    );
}

#[test]
fn nested_roles_and_anonymous_names() {
    check(
        r#"
        const a = {}, b = {};
        let f;
        const v = (a.x ??= b.x ??= function () {});
        f ??= () => 1;
        [v === a.x && v === b.x,v.name,f.name];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::String("".encode_utf16().collect()),
            Value::String("f".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn unresolved_optional_callee_still_requires_a_binding() {
    check(
        "notBound?.(99);",
        Outcome::Abrupt(pigiron::vm::GuestError::ReferenceError),
    );
    check(
        "let n=0; globalThis.missing?.(++n); n;",
        Outcome::Value(Value::Number(0.0)),
    );
}

#[test]
fn eval_named_method_keeps_its_ordinary_receiver() {
    check(
        "const o={ eval(x) { return this === o && x; } }; o.eval?.(42);",
        Outcome::Value(Value::Number(42.0)),
    );
}

#[test]
fn super_reference_requires_a_bound_receiver_before_its_key_runs() {
    check(
        r#"
        let trace = '';
        class Base { set x(v) { trace += this.id + v; } }
        class D extends Base {
            constructor() {
                try { super[(trace += 'k', 'x')] ??= 1; } catch (e) {
                    if (e instanceof ReferenceError) trace += 'r';
                }
                try { super[(trace += 'c', 'm')]?.(); } catch (e) {
                    if (e instanceof ReferenceError) trace += 'r';
                }
                super();
                this.id = 'D';
                super.x ??= 5;
            }
        }
        new D(); trace;
    "#,
        Outcome::Value(Value::String("rrD5".encode_utf16().collect())),
    );
}
