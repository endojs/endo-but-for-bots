//! Direct strict-Script witnesses for the profile 34 semantics registry.

#![cfg(feature = "conformance-cli")]

use pigiron::{
    compiler::CompileError,
    heap::{Heap, ObjectKind, Value},
    program_wire::{
        compile_artifact_for_profile, install_for_profile, ProgramError, ScriptProfile,
    },
    store::{MemoryStore, Store},
    vm::{create_derived_classes_compartment, evaluate, DeliveryProgress, Evaluation, GuestError},
};

const PROFILE: ScriptProfile = ScriptProfile::DerivedClasses;

enum Outcome<'a> {
    Value(Value),
    Array(&'a [Value]),
    Abrupt(GuestError),
}

fn check(source: &str, expected: Outcome<'_>) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{error:?}: {source}"));
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_derived_classes_compartment(&mut group, 1, &[]).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let (progress, observed) = evaluate(&mut group, 1, source, 1_000_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}: {source}"
    );
    match (expected, observed) {
        (Outcome::Abrupt(expected), Some(Evaluation::Abrupt(observed))) => {
            assert_eq!(observed, expected, "{source}");
        }
        (Outcome::Value(expected), Some(Evaluation::Completed(observed))) => {
            assert_eq!(observed, expected, "{source}");
        }
        (Outcome::Array(expected), Some(Evaluation::Completed(Value::Object(array)))) => {
            let mut heap = Heap::new(&mut group);
            let read = |heap: &mut Heap<'_, _>, key: &str| {
                heap.get_property(array, &key.encode_utf16().collect::<Vec<_>>())
                    .unwrap()
            };
            assert_eq!(heap.kind(array).unwrap(), ObjectKind::Array, "{source}");
            assert_eq!(
                read(&mut heap, "length"),
                Value::Number(expected.len() as f64),
                "{source}"
            );
            for (index, value) in expected.iter().enumerate() {
                assert_eq!(
                    &read(&mut heap, &index.to_string()),
                    value,
                    "index {index}: {source}"
                );
            }
        }
        (_, observed) => panic!("unexpected completion {observed:?}: {source}"),
    }
}

#[test]
fn heritage_reads_and_commits_before_computed_names() {
    use Value::{Bool, Number};

    check(
        "class A {} class B extends A {} const b = new B;
        [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === A.prototype,
         b instanceof B, B.length];",
        Outcome::Array(&[Bool(true), Bool(true), Bool(true), Number(0.0)]),
    );
    check(
        "let s = ''; class A {} function h() { s += 'h'; return A; }
        class B extends h() { [(s += 'x')]() {} [(s += 'y')]() {} } s;",
        Outcome::Value(Value::from("hxy")),
    );
    check(
        "let s = ''; function A() {} const H = A.bind(null);
        Object.defineProperty(H, 'prototype', { get() { s += 'p'; return A.prototype; } });
        class B extends H { [(s += 'k')]() {} }
        [s, Object.getPrototypeOf(B.prototype) === A.prototype];",
        Outcome::Array(&[Value::from("pk"), Bool(true)]),
    );
    check(
        "let s = 0;
        try { class C extends C { [(s = 1)]() {} } }
        catch (e) { s += e.name === 'ReferenceError' ? 2 : 4; } s;",
        Outcome::Value(Number(2.0)),
    );
    check(
        "function A() {} A.prototype = null; class B extends A {}
        [Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === null];",
        Outcome::Array(&[Bool(true), Bool(true)]),
    );
    check(
        "class A {} class B extends A.bind(null) {}",
        Outcome::Abrupt(GuestError::TypeError),
    );
}

#[test]
fn superclass_snapshot_precedes_argument_effects_and_validation_follows_them() {
    use Value::Number;

    check(
        "class A { constructor() { this.a = 1; } } class Z { constructor() { this.a = 2; } }
        class B extends A { constructor() { super(Object.setPrototypeOf(B, Z)); } }
        [(new B).a, (new B).a];",
        Outcome::Array(&[Number(1.0), Number(2.0)]),
    );
    check(
        "let seen = 0; class A {} class B extends A { constructor() { super((seen += 1)); } }
        Object.setPrototypeOf(B, null);
        try { new B; } catch (e) { seen += e.name === 'TypeError' ? 2 : 4; } seen;",
        Outcome::Value(Number(3.0)),
    );
    check(
        "let seen = 0;
        class A { constructor() { seen += 1; } }
        class B extends A {
            constructor() { super(); try { super(); } catch (e) { this.name = e.name; } }
        }
        const b = new B; [seen, b.name];",
        Outcome::Array(&[Number(2.0), Value::from("ReferenceError")]),
    );
    check(
        "let n = 0;
        class A { constructor() { if (++n === 1) throw 17; } }
        class B extends A {
            constructor() { try { super(); } catch (e) { if (e !== 17) throw e; } super(); }
        }
        [(new B) instanceof B, n];",
        Outcome::Array(&[Value::Bool(true), Number(2.0)]),
    );
}

#[test]
fn explicit_completion_and_lexical_receiver_binding() {
    use Value::{Bool, Number};

    check(
        "class C extends null { constructor() { return {}; } }
        [Object.getPrototypeOf(C) === Object.getPrototypeOf(function () {}),
         Object.getPrototypeOf(C.prototype) === null, new C instanceof C];",
        Outcome::Array(&[Bool(true), Bool(true), Bool(false)]),
    );
    for (source, error) in [
        ("class C extends null {} new C;", GuestError::TypeError),
        (
            "class C extends null { constructor() {} } new C;",
            GuestError::ReferenceError,
        ),
        (
            "class C extends null { constructor() { return null; } } new C;",
            GuestError::TypeError,
        ),
    ] {
        check(source, Outcome::Abrupt(error));
    }
    check(
        "class A {} class B extends A {
            constructor(f = () => this) {
                let early; try { f(); } catch (e) { early = e.name; }
                const x = super(); x.v = [early, f() === x, new.target === B];
            }
        }
        (new B).v;",
        Outcome::Array(&[Value::from("ReferenceError"), Bool(true), Bool(true)]),
    );
    check(
        "let f; class A {} class B extends A {
            constructor() { f = () => super(); return {}; }
        }
        const replacement = new B; const bound = f(); [replacement === bound, bound instanceof B];",
        Outcome::Array(&[Bool(false), Bool(true)]),
    );
    check(
        "let n = 0; class A {} class B extends A {
            constructor() { try { super[n++]; } catch (e) { super(); this.kind = e.name; } }
        }
        const b = new B; [n, b.kind];",
        Outcome::Array(&[Number(0.0), Value::from("ReferenceError")]),
    );
    check(
        "class A {} class B extends A {
            constructor() { try { return false; } finally { return super(); } }
        }
        new B instanceof B;",
        Outcome::Value(Bool(true)),
    );
}

#[test]
fn default_forwarding_preserves_actual_arguments_and_bound_new_target() {
    use Value::{Bool, Number};

    check(
        "let n = 0;
        function A(x, y) { n = x * 10 + y; this.target = new.target; }
        const H = A.bind(null, 2); H.prototype = A.prototype;
        class B extends H {}
        const T = B.bind(null, 5); const b = new T;
        [n, b.target === B, b instanceof A, b instanceof B];",
        Outcome::Array(&[Number(25.0), Bool(true), Bool(true), Bool(true)]),
    );
    // The shared Array prototype is frozen. An own iterator on an Array payload
    // must be untouched when passed as an argument and used once by explicit spread.
    check(
        "let iterations = 0;
        class A { constructor(a, b) { this.a = a; this.b = b; } }
        class B extends A {}
        const args = [8, 9];
        Object.defineProperty(args, Symbol.iterator, { value() {
            ++iterations;
            return Array.prototype[Symbol.iterator].call(this);
        } });
        const one = new B(args);
        const untouched = iterations === 0 && one.a === args && one.b === undefined;
        const spread = new B(...args);
        [untouched, iterations, spread.a, spread.b, B.length];",
        Outcome::Array(&[
            Bool(true),
            Number(1.0),
            Number(8.0),
            Number(9.0),
            Number(0.0),
        ]),
    );
}

#[test]
fn super_call_is_syntax_only_in_a_derived_receiver_context() {
    for source in [
        "class A {} class B extends A { constructor() { function f() { super(); } } }",
        "class A {} class B extends A { m() { super(); } }",
        "class B { constructor() { super(); } }",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(CompileError::ClassSyntax))
            ),
            "{source}"
        );
    }
}

#[test]
fn native_superclasses_create_their_actual_brands() {
    use Value::{Bool, Number};

    check(
        "const x = {}; class O extends Object {} const o = new O(x);
        [o === x, Object.getPrototypeOf(o) === O.prototype];",
        Outcome::Array(&[Bool(false), Bool(true)]),
    );
    check(
        "class A extends Array {} const a = new A(3);
        [Array.isArray(a), a.length, 0 in a, a instanceof A];",
        Outcome::Array(&[Bool(true), Number(3.0), Bool(false), Bool(true)]),
    );
    check(
        "class E extends TypeError {} const e = new E('x');
        [e instanceof E, e instanceof TypeError, e.message];",
        Outcome::Array(&[Bool(true), Bool(true), Value::from("x")]),
    );
    check(
        "class I extends Iterator { next() { return { done: true }; } }
        const i = new I;
        [i instanceof I, i[Symbol.iterator]() === i, i.next().done];",
        Outcome::Array(&[Bool(true), Bool(true), Bool(true)]),
    );
    check(
        "class S extends Symbol { constructor() { return {}; } }
        [Object.getPrototypeOf(S) === Symbol, new S instanceof S];",
        Outcome::Array(&[Bool(true), Bool(false)]),
    );
    check(
        "class B extends Boolean {} class N extends Number {} class S extends String {}
        const b = new B(1), n = new N('12'), s = new S('xy');
        [b instanceof B, b.valueOf(), n instanceof N, n.valueOf(),
         s instanceof S, s[1], s.valueOf()];",
        Outcome::Array(&[
            Bool(true),
            Bool(true),
            Bool(true),
            Number(12.0),
            Bool(true),
            Value::from("y"),
            Value::from("xy"),
        ]),
    );
    check(
        "class E extends AggregateError {} const e = new E([8], 'x', { cause: 9 });
        [e instanceof E, e instanceof AggregateError, e.message, e.errors[0], e.cause];",
        Outcome::Array(&[
            Bool(true),
            Bool(true),
            Value::from("x"),
            Number(8.0),
            Number(9.0),
        ]),
    );
    check(
        "let seen;
        class M extends Map {
            set(k, v) { seen = Object.getPrototypeOf(this) === M.prototype; return super.set(k, v); }
        }
        const m = new M([[1, 2]]);
        [seen, m instanceof M, m.get(1), m.size];",
        Outcome::Array(&[Bool(true), Bool(true), Number(2.0), Number(1.0)]),
    );
    check(
        "let seen;
        class S extends Set {
            add(v) { seen = Object.getPrototypeOf(this) === S.prototype; return super.add(v); }
        }
        const s = new S([7]); [seen, s instanceof S, s.has(7), s.size];",
        Outcome::Array(&[Bool(true), Bool(true), Bool(true), Number(1.0)]),
    );
    check(
        "let resolve; class P extends Promise {}
        const p = new P(r => { resolve = r; }); resolve(3);
        [p instanceof P, p instanceof Promise, typeof resolve];",
        Outcome::Array(&[Bool(true), Bool(true), Value::from("function")]),
    );
    check(
        "class B extends ArrayBuffer {} class U extends Uint8Array {}
        const b = new B(4), u = new U(b, 1, 2); u[1] = 9;
        [b instanceof B, b.byteLength, u instanceof U, u.buffer === b,
         u.byteOffset, u.length, new Uint8Array(b)[2]];",
        Outcome::Array(&[
            Bool(true),
            Number(4.0),
            Bool(true),
            Bool(true),
            Number(1.0),
            Number(2.0),
            Number(9.0),
        ]),
    );
    check(
        "class C extends Compartment {} const c = new C({ sample: 41 });
        [Object.getPrototypeOf(c) === C.prototype, c.globalThis.sample, typeof sample];",
        Outcome::Array(&[Bool(true), Number(41.0), Value::from("undefined")]),
    );
}
