use pigiron::{
    compiler::{compile_script_for_profile, CompileError, Op, ScriptProfile},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

const PROFILE: ScriptProfile = ScriptProfile::NewTarget;

#[test]
fn new_target_and_capture_compile_deterministically() {
    for source in [
        "function F(x = new.target) { return new.target; }",
        "function F() { return y => () => new.target; }",
        "function F() { return () => ({ [Symbol.iterator]: () => new.target }); }",
    ] {
        let first = compile_artifact_for_profile(source, PROFILE).unwrap();
        let second = compile_artifact_for_profile(source, PROFILE).unwrap();
        assert_eq!(first.bytes(), second.bytes(), "{source}");
        assert_eq!(first.identity(), second.identity(), "{source}");
        let verified = load_artifact(first.bytes()).unwrap();
        assert!(verified
            .functions()
            .iter()
            .any(|function| function.ops.contains(&Op::LoadNewTarget)));
        assert!(compile_script_for_profile(source, ScriptProfile::BaseClasses).is_err());
    }
}

#[test]
fn lexical_capture_does_not_cross_the_non_arrow_boundary() {
    let artifact = compile_artifact_for_profile(
        "function F() {
            return [
                () => () => new.target,
                (x = () => new.target) => x,
                () => function G(x = new.target) { return () => new.target; },
                () => 1,
                async () => new.target
            ];
        }",
        PROFILE,
    )
    .unwrap();
    let verified = load_artifact(artifact.bytes()).unwrap();
    let count = verified
        .functions()
        .iter()
        .filter(|function| function.captures_new_target)
        .count();
    assert_eq!(count, 6);
    assert!(verified
        .functions()
        .iter()
        .any(|function| function.is_async && function.captures_new_target));
    assert_eq!(
        verified
            .functions()
            .iter()
            .filter(|function| function.is_arrow && !function.captures_new_target)
            .count(),
        2
    );
}

#[test]
fn literal_tokens_inherit_only_a_function_context_and_are_values() {
    for source in [
        "new.target;",
        "if (false) { (() => new.target); }",
        "(x = new.target) => x;",
        "({ [new.target]() {} });",
        "function F() { return new.t\\u0061rget; }",
        "function F() { return n\\u0065w.target; }",
        "function F() { new.target = F; }",
        "function F() { ++new.target; }",
        "function F() { (new.target)++; }",
        "class C { [new.target]() {} }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::NewTargetSyntax),
            "{source}"
        );
    }
    assert_eq!(
        compile_script_for_profile("function F() { return delete (F); }", PROFILE),
        Err(CompileError::Syntax)
    );
    for source in [
        "function F() { return new /* comment */ .\n target.prototype; }",
        "function F() { return new\n.\ntarget(); }",
        "function F() { return { [new.target]() { return new.target; } }; }",
        "function F() { return class C { [new.target]() { return new.target; } }; }",
        "class C { constructor(x = new.target) {} get x() { return new.target; } }",
        "({ set x(v = new.target) {}, async x() { return new.target; }, *g() { yield new.target; } });",
        "function F() { return delete (new.target); }",
        "function F() { return delete !new.target; }",
        "delete (1 + 2);",
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        load_artifact(artifact.bytes()).unwrap();
    }
    assert_eq!(
        compile_script_for_profile("class C extends Object {}", PROFILE),
        Err(CompileError::Unsupported)
    );
    assert_eq!(
        compile_script_for_profile("delete (1 + 2);", ScriptProfile::BaseClasses),
        Err(CompileError::Unsupported)
    );
}

#[cfg(feature = "conformance-cli")]
#[test]
fn computed_named_arrow_gets_the_target_through_a_forwarding_arrow() {
    assert_script_is_true(
        "
        function F() { return () => ({ [Symbol.iterator]: () => new.target }); }
        const o = new F()();
        o[Symbol.iterator]() === F && o[Symbol.iterator].name === '[Symbol.iterator]';
        ",
    );
}

#[cfg(feature = "conformance-cli")]
#[test]
fn deleting_a_value_evaluates_it_once_and_propagates_a_throw() {
    assert_script_is_true(
        "
        let seen = 0;
        let caught;
        function fail() { ++seen; throw 42; }
        function F() { return { result: delete (new.target, ++seen) }; }
        const result = new F();
        try { delete fail(); } catch (e) { caught = e; }
        const o = { x: 1 };
        result.result === true && seen === 2 && caught === 42 &&
            delete (o.x) && !('x' in o);
        ",
    );
}

#[cfg(feature = "conformance-cli")]
fn assert_script_is_true(source: &str) {
    use pigiron::{
        heap::Value,
        program_wire::install_for_profile,
        store::{MemoryStore, Store},
        vm::{create_new_target_compartment, evaluate, Evaluation},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_new_target_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let (_, completion) = evaluate(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(completion, Some(Evaluation::Completed(Value::Bool(true)))),
        "{completion:?}"
    );
}
