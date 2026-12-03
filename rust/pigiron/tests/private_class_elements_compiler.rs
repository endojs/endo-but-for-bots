//! Compiler and verified-bytecode witnesses for the profile 38 grammar.

use pigiron::compiler::{
    compile_script_for_profile, ClassName, ClassRole, CompileError, MethodKind, Op, ScriptProfile,
};
use pigiron::program_wire::{compile_artifact_for_profile, load_artifact};

const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;

#[test]
fn rejects_private_parse_errors_across_all_lexical_contexts() {
    for source in [
        r"class C { #f; #\u0066; }",
        r"class C { #\u0063onstructor; }",
        r"class C { #\u0030; }",
        "class C { # x; }",
        "class C { get #x() {} get #x() {} }",
        "class C { set #x(v) {} static get #x() {} }",
        "class C { get #x() {} set #x(v) {} #x; }",
        "class C { get #x(v) {} }",
        "class C { set #x(...v) {} }",
        "class C { #x; m() { return; this.#undeclared; } }",
        "class C { #x; m(x = () => this.#undeclared) {} }",
        "class C { #x = (() => this.#undeclared)(); }",
        "class C { static { this.#undeclared; } }",
        "class C { [this.#undeclared]() {} }",
        "class C { #x; m() { super.#x; } }",
        "class C { #x; m(o) { return #x; } }",
        "class C { #x; m(o) { return o[#x]; } }",
        "class C { #x; m(o) { return -#x in o; } }",
        "class C { #x; m(o) { return 1 + #x in o; } }",
        "class C { #x; m(o) { for (#x in o; ; ) {} } }",
        "class C { #x; m(o) { delete ((o.#x)); } }",
        "class C { #x; m(o) { delete ((o?.#x)); } }",
        "class C { #x; m(o) { return o?.#undeclared; } }",
        "class C { #x; m(o) { return o?.foo.#undeclared; } }",
        "class C { #x; m(o) { o.#undeclared &&= 1; } }",
        "class C extends (#x in {} ? Object : null) { #x; }",
        "class C { m(o) { return class extends o.#x { #x; }; } }",
        "o.#outside;",
        "o.#;",
        "o?.#;",
        "({ #x: 1 });",
        "class C { #x; m() { return { get #x() {} }; } }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::ClassSyntax),
            "{source}"
        );
    }
}

#[test]
fn retains_historical_and_independent_admission_gates() {
    for source in [
        "class C { #x; }",
        "class C { m(o) { return o.#x; } }",
        "class C { #x; m(o) { return #x in o; } }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, ScriptProfile::PublicClassElements),
            Err(CompileError::Unsupported),
            "{source}"
        );
    }

    for source in [
        "class C { #x; m(o) { return o?.#x; } }",
        "class C { #x; m(o) { return delete (o?.#x.value); } }",
        "class C { #x; m(o) { [o.#x] = [1]; } }",
        "class C { #x; m(o) { for ([o.#x] of [[1]]) {} } }",
        "class C { #x; m(o) { return o.#x ??= 0; } }",
        "class C { async *#x() {} }",
        "#!/bin/sh\nclass C { #x; }",
        "/[#-0]/;",
        "/# /;",
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::Unsupported),
            "{source}"
        );
    }
}

#[test]
fn lowers_private_modes_and_retains_synthetic_entry_kinds() {
    let source = r#"
        class C {
            #prototype;
            static #\u{2118} = (class {});
            get #if() { return this.#prototype; }
            set #if(value) { this.#prototype = value; }
            #m() {}
            *#g() { yield this.#if; }
            async #a() { return this.#if; }
            run(o) {
                if (#\u{69}f in o) {
                    ++o.#if; --o.#if; o.#if++; o.#if--;
                    o.#if += 3;
                    for (o.#if of [0]) {}
                    for (o.#if in {p: 0}) {}
                    (o.#m)(...[0]);
                    (o.#m)`raw`;
                }
                return o.#if;
            }
        }
    "#;
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let key = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    assert!(program.ops().iter().any(|op| matches!(op,
        Op::ClassPrivateField { name, initializer: None, is_static: false }
            if *name == key("#prototype")
    )));
    assert!(program.ops().iter().any(|op| matches!(op,
        Op::ClassPrivateField { name, initializer: Some(_), is_static: true }
            if *name == key("#℘")
    )));
    assert!(program.functions().iter().any(|f| {
        f.class_role == Some(ClassRole::FieldInitializer)
            && f.ops.iter().any(|op| {
                matches!(
                    op,
                    Op::ClassBegin {
                        name: ClassName::FieldKey,
                        ..
                    }
                )
            })
    }));
    for kind in [MethodKind::Getter, MethodKind::Setter] {
        assert!(program
            .functions()
            .iter()
            .any(|f| { f.class_role == Some(ClassRole::Member) && f.method == Some(kind) }));
    }

    let run = program.functions().last().unwrap();
    assert!(run.ops.contains(&Op::PrivateIn(key("#if"))));
    for mode in 0..=3 {
        assert!(run.ops.contains(&Op::PrivateUpdate {
            name: key("#if"),
            mode
        }));
    }
    for mode in 0..=1 {
        assert!(run.ops.contains(&Op::PrivateSet {
            name: key("#if"),
            mode
        }));
    }
    assert!(run.ops.windows(2).any(|pair| matches!(
        pair,
        [Op::Dup, Op::PrivateGet(name)] if *name == key("#m")
    )));
}

#[test]
fn accepts_lexical_references_in_heritage_body_defaults_and_dead_code() {
    for source in [
        "class A { #x; make() { const a = this; return class B extends (#x in a ? Object : null) { #x; m(o) { return #x in o; } }; } }",
        "class A { [(globalThis.probe = o => #x in o, 'm')]() {} #x; }",
        "class A { #x; m(x = () => this.#x) { function g(o) { return o.#x; } return x; g(this); } }",
        "class A { #x; static { globalThis.read = (o => o.#x); } }",
        "function f() { return; class A { #x; x = () => this.#x; } }",
        "class A { #x; m(v) { if (v) { return this.#x; } return 0; } }",
        "class A { #x; m() { for (const x of [0]) { return this.#x; } } }",
        "class A { #x; m() { try { throw 1; } catch (e) { return this.#x; } } }",
        "class A { #x; m() { function f(o) { return o.#x; } function f() {} return f; } }",
        "class A { #x; *m() { function f(o) { return o.#x; } function f() {} yield f; } }",
        "function f() { class A { #x; m() { return this.#x; } } } function f() {}",
        "class A { #x; f(o) { for ((#x in o); false;) {} return #x in o ? o.#x : 0; } }",
        r"class A { #\u{10400}\u200c; f(o) { return o.#𐐀\u200c; } }",
    ] {
        compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}
