//! Native grammar and access-order witnesses for Script profile 39.
#![forbid(unsafe_code)]

use pigiron::{
    compiler::{compile_script_for_profile, CompileError, Op},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{create_optional_chains_and_logical_assignment_compartment, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::OptionalChainsAndLogicalAssignment;

fn assert_native(source: &str, checks: usize) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_optional_chains_and_logical_assignment_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    #[cfg(feature = "conformance-cli")]
    let progress = {
        use pigiron::{
            heap::Value,
            vm::{evaluate, Evaluation},
        };
        let (progress, result) = evaluate(&mut group, 1, source, 200_000).unwrap();
        assert!(
            matches!(result, Some(Evaluation::Completed(Value::Undefined))),
            "{result:?}: {source}"
        );
        progress
    };
    #[cfg(not(feature = "conformance-cli"))]
    let progress = pigiron::vm::run_delivery(&mut group, 1, source, 200_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "done".into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "done").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, vec![1; checks]);
}

#[test]
fn grammar_and_profile_cutoffs() {
    for source in [
        "if (false) a?.b = 1;",
        "if (false) (a?.b) += 1;",
        "if (false) a?.b &&= import('x');",
        "if (false) a?.b **= 1;",
        "if (false) eval &&= 1;",
        "if (false) eval?.() = 1;",
        "class C { f() { return (eval)?.(null?.#missing); } }",
        "if (false) arguments ||= 1;",
        "if (false) f() ??= 1;",
        "if (false) 1 &&= 2;",
        "if (false) ++(a?.b);",
        "if (false) a?.b++;",
        "if (false) [(a?.b)] = [];",
        "if (false) ({x: a?.b} = {});",
        "for ((a?.b) of []) {}",
        "for (a?.b in {}) {}",
        "new a?.b();",
        "new a?.();",
        "a?.b``;",
        "a?.b\n``;",
        "a?.``;",
        "a?.b.();",
        "a?.b.[0];",
        "class C { f() { return super?.x; } }",
        "class C { f() { return super?.(); } }",
        "class C { #x; f() { return super.#x; } }",
        "({ f() { return super.#x; } });",
        "class C { f() { return null?.#missing; } }",
        "class C { #x; f() { return delete (null?.#x); } }",
        "class C { #x; f() { return this.#x ||= null?.#missing; } }",
        "class C extends (null?.#x) { #x; }",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Syntax
                    | CompileError::OptionalChainSyntax
                    | CompileError::LogicalAssignmentSyntax
                    | CompileError::TemplateSyntax
                    | CompileError::ClassSyntax
                    | CompileError::ForInSyntax { .. })
            ),
            "{source}"
        );
    }
    for source in ["a?.", "a?.(", "a?.(x,", "a?.(x", "a?.[", "a?.[x"] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE).unwrap_err(),
            CompileError::OptionalChainSyntax,
            "{source}"
        );
    }
    for source in ["eval?.('name');", "(eval)?.('name');"] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE).unwrap_err(),
            CompileError::Unsupported,
            "{source}"
        );
    }
    let previous = ScriptProfile::PrivateClassElements;
    for source in [
        "a?.b;",
        "a.b ??= 2;",
        "class C { #x; f() { return this.#x ||= 1; } }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, previous).unwrap_err(),
            CompileError::Unsupported,
            "{source}"
        );
        assert!(
            compile_script_for_profile(source, PROFILE).is_ok(),
            "{source}"
        );
    }
    for source in ["let x; x ??= 2;", "true?.3:4;"] {
        assert_eq!(
            compile_script_for_profile(source, previous).unwrap().ops(),
            compile_script_for_profile(source, PROFILE).unwrap().ops(),
            "{source}"
        );
    }
    for source in [
        "new (a?.b)();",
        "new A()?.b;",
        "(a?.b)``;",
        "class C { #x; f() { return delete this?.#x.p; } }",
        "class C { #x; f() { return delete (this?.#x()); } }",
        "class C { #x; f() { return this?.#\\u0078; } }",
        "class C { #x; f() { return class D extends this?.#x { #x; }; } }",
        "class C { #x; f() { return class D { [(this?.#x)]() {} }; } }",
        "function f(x = a?.b) {}",
        "async function f() { return a?.[await b]; }",
        "function* g() { return a?.m(yield 2); }",
        "for ((a?.b).x in {}) {}",
    ] {
        compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    }
}

#[test]
fn optional_segments_obey_expression_depth_bound() {
    let admitted = format!("a{};", "?.p".repeat(63));
    compile_artifact_for_profile(&admitted, PROFILE).unwrap();
    let beyond = format!("a{};", "?.p".repeat(64));
    assert_eq!(
        compile_script_for_profile(&beyond, PROFILE).unwrap_err(),
        CompileError::SourceLimit
    );
}

#[test]
fn logical_member_modes_survive_relocation() {
    let source = r#"
        const o = {};
        switch (0) {
          case 0:
            o.a &&= 1;
            (o.b) ||= 2;
            o.c ??= o.d ||= 3;
        }
    "#;
    let program = compile_script_for_profile(source, PROFILE).unwrap();
    let mut modes = Vec::new();
    for (index, op) in program.ops().iter().enumerate() {
        if let Op::LogicalMemberBranch { mode, target } = op {
            assert!(index < *target as usize - 1);
            assert!(matches!(program.ops()[index - 1], Op::GetMemberReference));
            assert!(matches!(
                program.ops()[*target as usize - 1],
                Op::SetMemberReference
            ));
            modes.push(*mode);
        }
    }
    assert_eq!(modes, [0, 1, 2, 1]);
    compile_artifact_for_profile(source, PROFILE).unwrap();
}

#[test]
fn optional_access_and_calls() {
    assert_native(
        r#"
        let log = '';
        const n = null;
        const o = {
          get m() {
            log += 'g';
            return function (x) { return this === o && x; };
          },
          bad: 0,
          get untouched() { log += 'u'; }
        };
        const skipped = n?.[(log += 'k', 'm')](log += 'a').p;
        try { (n?.m)(log += 'b'); } catch (e) { log += e instanceof TypeError ? 't' : 'f'; }
        const grouped = (o?.m)?.(...[3]);
        const spread = o?.m(...[4]);
        try { o.bad?.(log += 'a'); } catch (e) { log += e instanceof TypeError ? 't' : 'f'; }
        const d1 = delete (o?.untouched);
        const d2 = delete n?.[(log += 'z', 'x')];
        const d3 = delete o?.untouched?.();
        const decimal = true?.3:4;
        const values = [(0)?.toString(), false?.valueOf(), ''?.length, NaN?.toString()];

        function ctor(x) { this.x = x; }
        const factory = { make: ctor };
        const x = new (factory?.make)(9);
        const y = new ctor(8)?.x;
        emit(new Uint8Array([
          skipped === undefined, log === 'btggat', grouped === 3, spread === 4,
          d1 && d2 && d3 && Object.getOwnPropertyDescriptor(o, 'untouched') === undefined, decimal === 0.3,
          values[0] === '0' && values[1] === false && values[2] === 0 && values[3] === 'NaN',
          x.x === 9 && y === 8
        ]));
        "#,
        8,
    );
}

#[test]
fn reference_consumers_and_consecutive_calls() {
    assert_native(
        r#"
        let first, log = '';
        const o = {
          tag(strings, x) {
            const prior = first;
            first = strings;
            return this === o && (!prior || prior === strings) && x;
          },
          f() {
            return this === o && function () {
              return this === undefined && function () { return this === undefined; };
            };
          }
        };
        function tag(x) { return (o?.tag)`a${x}`; }
        const terminal = (o?.f())()();
        const continued = o?.f()?.()?.();
        const n = null;
        const early = n?.f()?.()?.();
        const late = { f() { return () => null; } }?.f()?.()?.(log += 's');
        const mixed = { f() { return () => o; } }?.f()?.()?.f()?.()?.();
        const comma = (0, o?.f)?.();
        try { (n?.tag)`x${log += 'a'}`; } catch (e) { log += e instanceof TypeError ? 't' : 'f'; }
        try { (n?.p).x ??= (log += 'r', 1); } catch (e) { log += e instanceof TypeError ? 't' : 'f'; }
        emit(new Uint8Array([
          tag(1) === 1 && tag(2) === 2, terminal, continued,
          early === undefined && late === undefined, mixed, comma === false, log === 'att'
        ]));
        "#,
        7,
    );
}

#[test]
fn private_lexical_owners_and_super_call_receiver() {
    assert_native(
        r#"
        let s = '';
        class C {
          #m(x) { return this.#v + x; }
          #v = 2;
          #o = { x: 3 };
          static #Parent = class {};
          static build() {
            return class D extends this?.#Parent {
              #Parent = 6;
              read() { return this?.#Parent; }
            };
          }
          f(o) { return (o?.#m)?.((s += 'a', 3)); }
          read() {
            const removed = delete this?.#o.x;
            const inner = class { #v = 5; f() { return this?.#\u0076; } };
            return [removed && Object.getOwnPropertyDescriptor(this.#o, 'x') === undefined, new inner().f(), this?.#v];
          }
        }
        class Base {
          constructor() { this.id = 9; }
          get m() { s += 'g'; return function () { return this.id; }; }
        }
        class Derived extends Base {
          constructor() { super()?.id; }
          f() { return super.m?.(...[]); }
        }
        const c = new C(), a = c.f(c), b = c.f(null);
        try { c.f({}); } catch (e) { s += e instanceof TypeError ? 't' : 'f'; }
        const [removed, nested, own] = c.read();
        const d = new Derived(), D = C.build();
        emit(new Uint8Array([
          a === 5, b === undefined, s === 'at', removed && nested === 5 && own === 2,
          d.f() === 9 && s === 'atg', new D().read() === 6
        ]));
        "#,
        6,
    );
}

#[test]
fn logical_assignment_canonical_keys_and_nested_arms() {
    assert_native(
        r#"
        let s = '';
        const p = Symbol('p');
        const key = { [Symbol.toPrimitive]() { s += 'k'; return p; } };
        const publicTarget = { get [p]() { s += 'g'; return 0; }, set [p](v) { s += v; } };
        const v = (publicTarget[(s += 'e', key)] ||= (s += 'r', 'w'));
        const ordinary = s;
        s = '';
        const nullKey = { toString() { s += 'k'; return 'p'; } };
        try { null[(s += 'e', nullKey)] ??= (s += 'r', 1); }
        catch (e) { s += e instanceof TypeError ? 't' : 'f'; }
        const nullOrder = s;
        s = '';
        const a = { get x() { return 9; }, set x(v) { s += 'a'; } };
        const b = { get x() { s += this.id; return null; }, set x(v) { s += this.id + v; } };
        const o = { id: 'o', f() {
          return super[(Object.setPrototypeOf(o, b), { toString() { s += 'k'; return 'x'; } })]
            ??= (Object.setPrototypeOf(o, a), s += 'r', 7);
        } };
        Object.setPrototypeOf(o, a);
        const superValue = o.f(), superOrder = s;
        class C {
          #v = null;
          get #p() { return this.#v; }
          set #p(x) { this.#v = x; }
          #m() {}
          f() {
            const a = this.#p ??= 2, b = (this.#p) &&= 3, c = this.#m ||= 0;
            let err;
            try { this.#m &&= 9; } catch (e) { err = e instanceof TypeError; }
            return a === 2 && b === 3 && c === this.#m && err && this.#v === 3;
          }
        }
        const x = {}, y = {};
        let f;
        const anonymous = (x.p ??= y.p ??= function () {});
        f ??= () => 1;
        emit(new Uint8Array([
          v === 'w', ordinary === 'ekgrw', nullOrder === 'et',
          superValue === 7 && superOrder === 'koro7', new C().f(),
          anonymous === x.p && anonymous === y.p, anonymous.name === '' && f.name === 'f'
        ]));
        "#,
        7,
    );
}
