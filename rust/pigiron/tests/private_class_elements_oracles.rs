//! Native strict-Script witnesses for private class elements.
#![cfg(feature = "conformance-cli")]

#[path = "support/script_oracle.rs"]
mod script_oracle;

use pigiron::{
    heap::Value,
    program_wire::ScriptProfile,
    store::{MemoryStore, Store},
    vm::create_private_class_elements_compartment,
};
use script_oracle::Outcome;

fn check(source: &str, expected: Outcome<'_>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_private_class_elements_compartment(&mut group, 1, &[]).unwrap();
    script_oracle::check(
        &mut group,
        ScriptProfile::PrivateClassElements,
        source,
        expected,
    );
}

#[test]
fn per_evaluation_identity_method_sharing() {
    check(
        r#"
        function make() { return class { #x = 2;
        #m() { return this.#x;
        } has(o) { return #x in o;
        } get() { return this.#m;
        } };
        } const A = make(), B = make(), a = new A(), a2 = new A(), b = new B();
        [a.has(a2),a.has(b),a.get() === a2.get(),a.get() === b.get(),a.get().name,a.get().call(a)];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(false),
            Value::String("#m".encode_utf16().collect()),
            Value::Number(2.0),
        ]),
    );
}

#[test]
fn lexical_owner_heritage_body() {
    check(
        r#"
        class Base {} class A { #x;
        make() { const o = this;
        return class B extends (#x in o ? Base : null) { #x;
        outer(o) { return #x in o;
        } };
        } } const a = new A(), B = a.make(), b = new B();
        [b instanceof Base,b.outer(a),b.outer(b)];
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Bool(false), Value::Bool(true)]),
    );
}

#[test]
fn discovery_captures_later_declaration() {
    check(
        r#"
        let has;
        class C { [(has = o => #later in o, 'm')]() {} #later;
        } const c = new C();
        [has(c),has(C.prototype),has(Object.create(c))];
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Bool(false), Value::Bool(false)]),
    );
}

#[test]
fn selected_building_owner_an_ancestor() {
    check(
        r#"
        let probe;
        function call(f) { return f({});
        } class C { [(probe = o => #x in o, call(probe) ? 'bad' : 'ok')]() { return 2;
        } #x;
        } const c = new C();
        [c.ok(),probe(c)];
    "#,
        Outcome::Array(&[Value::Number(2.0), Value::Bool(true)]),
    );
}

#[test]
fn methods_accessors_before_fields_blocks() {
    check(
        r#"
        let log = '';
        class C { x = (log += this.#m(), 1);
        #y = (log += this.#n, 2);
        static { log += this.#s();
        } static p = (log += 'p', 0);
        static #q = (log += 'q', 3);
        #m() { return 'm';
        } get #n() { return 'n';
        } static #s() { return 's';
        } } new C();
        log;
    "#,
        Outcome::Value(Value::String("spqmn".encode_utf16().collect())),
    );
}

#[test]
fn accessor_receiver_update() {
    check(
        r#"
        class C { #v = 1;
        get #x() { return this.#v;
        } set #x(v) { this.#v = v;
        } run() { return [this.#x++, ++this.#x, (this.#x += 5), this.#x];
        } } new C().run();
    "#,
        Outcome::Array(&[
            Value::Number(1.0),
            Value::Number(3.0),
            Value::Number(8.0),
            Value::Number(8.0),
        ]),
    );
}

#[test]
fn missing_brand_assignment_order() {
    check(
        r#"
        let log = '';
        class C { #x;
        static run(o) { try { o.#x = (log += 'a');
        } catch (e) {} try { o.#x += (log += 'b');
        } catch (e) {} try { #x in (log += 'c', 4);
        } catch (e) { log += e instanceof TypeError ? 't' : 'f';
        } } } C.run(null);
        log;
    "#,
        Outcome::Value(Value::String("act".encode_utf16().collect())),
    );
}

#[test]
fn frozen_repeated_replacement() {
    check(
        r#"
        const o = Object.freeze({});
        let writes = 0;
        class B { constructor() { return o;
        } } class D extends B { #x = ++writes;
        static has(o) { return #x in o;
        } static set(o) { o.#x = 5;
        return o.#x;
        } } const d = new D();
        let again;
        try { new D();
        } catch (e) { again = e instanceof TypeError;
        } [d === o,D.has(o),Object.isFrozen(o),D.set(o),again,writes,Object.getOwnPropertyDescriptor(o,'#x') !== undefined];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Number(5.0),
            Value::Bool(true),
            Value::Number(2.0),
            Value::Bool(false),
        ]),
    );
}

#[test]
fn locked_native_replacement() {
    check(
        r#"
        class B { constructor() { return Object;
        } } class D extends B { #x = 3;
        #m() { return this.#x;
        } static has(o) { return #x in o;
        } static call(o) { return o.#m();
        } } const o = new D();
        [o === Object,D.has(Object),D.has(Array),D.call(Object),Object.getOwnPropertyDescriptor(Object,'#x') !== undefined];
    "#,
        Outcome::Array(&[
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
            Value::Number(3.0),
            Value::Bool(false),
        ]),
    );
}

#[test]
fn static_name_inherited_constructor_distinction() {
    check(
        r#"
        class A { static #x = class { static observed = this.name;
        };
        static read() { return this.#x.observed;
        } static has(o) { return #x in o;
        } } class D extends A {} [A.read(),A.has(A),A.has(D),A.has(new D())];
    "#,
        Outcome::Array(&[
            Value::String("#x".encode_utf16().collect()),
            Value::Bool(true),
            Value::Bool(false),
            Value::Bool(false),
        ]),
    );
}

#[test]
fn field_function_naming_public_nonalias() {
    check(
        r#"
        class C { #prototype = (() => 9);
        '#prototype' = 4;
        run() { return [this.#prototype.name,this.#prototype(),this['#prototype'],Object.keys(this).join(',')];
        } } new C().run();
    "#,
        Outcome::Array(&[
            Value::String("#prototype".encode_utf16().collect()),
            Value::Number(9.0),
            Value::Number(4.0),
            Value::String("#prototype".encode_utf16().collect()),
        ]),
    );
}

#[test]
fn abandoned_discovery_escaped_lexical_capture() {
    check(
        r#"
        let probe;
        try { class C { [(probe = o => #x in o, 'm')]() {} [(() => { throw 3;
        })()]() {} #x;
        } } catch (e) {} probe({});
    "#,
        Outcome::Value(Value::Bool(false)),
    );
}

#[test]
fn failed_static_pass_retains_earlier_state() {
    check(
        r#"
        let C;
        try { class D { #x = 4;
        static { C = this;
        } static #y = 5;
        static stop = (() => { throw 7;
        })();
        static #z = 6;
        #m() { return this.#x;
        } static check(o) { return [#y in this, #z in this, o.#m()];
        } } } catch (e) {} C.check(new C());
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Bool(false), Value::Number(4.0)]),
    );
}

#[test]
fn private_substitute_derived_bind_on_throw() {
    check(
        r#"
        const o = {};
        let read;
        class B { constructor() { return o;
        } } class D extends B { #a = 2;
        #b = (() => { throw 3;
        })();
        constructor() { read = () => this;
        super();
        } static probe(o) { return [#a in o,#b in o];
        } } try { new D();
        } catch (e) {} [read() === o,D.probe(o)[0],D.probe(o)[1]];
    "#,
        Outcome::Array(&[Value::Bool(true), Value::Bool(true), Value::Bool(false)]),
    );
}

#[test]
fn a_private_member_access_on_an_unbranded_object_throws() {
    check(
        "class C { #v; static read(o) { return o.#v; } } C.read({});",
        Outcome::Abrupt(pigiron::vm::GuestError::TypeError),
    );
}
