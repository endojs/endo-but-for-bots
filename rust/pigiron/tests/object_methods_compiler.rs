use pigiron::{
    compiler::{compile_script_for_profile, CompileError, MethodKind, Op, ScriptProfile},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;

fn compiled(source: &str) -> pigiron::compiler::ScriptProgram {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    load_artifact(artifact.bytes()).unwrap()
}

#[test]
fn computed_keys_name_only_anonymous_creations_and_prepare_method_descriptors() {
    let program = compiled(
        "({
             [key()]: (() => 1), [other]: function named() {}, [third]: (0, function () {}),
             get [Symbol.iterator]() { return this; },
             set x(v = super.v) { super.v = v; },
             async ['a']({x}, ...rest) { return await super.f(x, ...rest); },
             get() {}, set() {}, async() {}, '__proto__'() {}
         })",
    );
    let methods = program
        .functions()
        .iter()
        .filter_map(|function| function.method.map(|method| (method, function)))
        .collect::<Vec<_>>();
    assert_eq!(methods.len(), 7);
    assert_eq!(methods[0].0, MethodKind::Getter);
    assert_eq!(methods[1].0, MethodKind::Setter);
    assert_eq!(methods[1].1.formals.unwrap().fixed, 1);
    assert_eq!(methods[1].1.formals.unwrap().arity, 0);
    assert_eq!(methods[2].0, MethodKind::Ordinary);
    assert!(methods[2].1.is_async);
    assert!(methods[2].1.formals.unwrap().has_rest);
    assert!(program.ops().windows(2).any(|pair| {
        matches!(
            pair,
            [
                Op::ObjectLiteralMakeNamed(1),
                Op::ObjectLiteralDefineComputed
            ]
        )
    }));
    assert_eq!(
        program
            .ops()
            .iter()
            .filter(|op| matches!(op, Op::ObjectLiteralMakeNamed(_)))
            .count(),
        1
    );
    assert!(program.ops().contains(&Op::MakeFunction(2)));
}

#[test]
fn super_references_use_the_correct_context_and_modes() {
    let program = compiled(
        "({
             method() {
                 const arrow = () => () => (super.m)(...xs);
                 const obj = { [super.key]() { return super.inner; } };
                 delete super[d()];
                 super[a()] = rhs();
                 super[b()] += rhs();
                 super[c()]++;
                 for (super[super.head] of src) {}
                 for (super.field in src) {}
                 return arrow;
             }
         })",
    );
    assert_eq!(
        program
            .functions()
            .iter()
            .filter(|function| function.inherits_home)
            .count(),
        2
    );
    let outer = &program.functions()[0];
    assert_eq!(outer.method, Some(MethodKind::Ordinary));
    assert!(outer.ops.contains(&Op::SuperFinish(2)));
    assert!(outer.ops.contains(&Op::SuperFinish(4)));
    assert!(outer
        .ops
        .windows(2)
        .any(|ops| ops == [Op::SuperReference(0), Op::SuperGet(2)]));
    assert!(outer
        .ops
        .windows(2)
        .any(|ops| ops == [Op::SuperReference(1), Op::SuperFinish(3)]));
    assert!(outer
        .ops
        .windows(2)
        .any(|ops| ops == [Op::ForOfStep, Op::SuperHeadBegin]));
    assert!(outer
        .ops
        .windows(2)
        .any(|ops| ops == [Op::ForInStep, Op::SuperHeadBegin]));
    assert!(program
        .functions()
        .iter()
        .any(|f| f.is_arrow && f.ops.contains(&Op::SuperGet(1))));
}

#[test]
fn certifies_early_errors_without_mistaking_excluded_methods_for_errors() {
    for source in [
        "({m() { return; super(); }})",
        "({m() { return; super; }})",
        "({m() { function inner(x = super.k) {} }})",
        "({ [super.x]() {} })",
        "({ get x(value) {} })",
        "({ set x() {} })",
        "({ set x(...rest) {} })",
        "({ set x({a, b:a}) {} })",
        "({ set x(a) { let a; } })",
        "({ m(a, a) {} })",
        "({ m({a: arguments}) {} })",
        "({ async m(await) {} })",
        "({ m(a = 0) { 'use strict'; } })",
        "({ async\nf() {} })",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::ObjectMethodSyntax)
            ),
            "{source}"
        );
    }
    for source in ["({*m() {}})", "({async *m() {}})", "class C { m() {} }"] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Unsupported)
            ),
            "{source}"
        );
    }
    // A generic parse failure inside a valid default is not an early-error proof.
    for source in [
        "({ m(x = function () { debugger; }) {} })",
        "({ set x(value = a?.b) {} })",
        "({ m(x = class {}) {} })",
        "({ m(x = /regexp/) {} })",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Syntax | CompileError::Unsupported)
            ),
            "{source}"
        );
    }
    for source in ["({m() {}})", "({[x]: y})", "({1e0: y})"] {
        assert!(
            matches!(
                compile_script_for_profile(source, ScriptProfile::ObjectRestSpread),
                Err(CompileError::Unsupported)
            ),
            "{source}"
        );
    }
}

#[test]
fn numeric_static_keys_use_ecmascript_shortest_decimal_spelling() {
    let program = compiled(
        "({0x0: 0, 1e0: 0, 1e-6: 0, 1e-7: 0, 1e21: 0, 5e-324: 0,
           1352529997329081.25: 0, 1.7976931348623157e308: 0, 1e400: 0, 1e-500: 0})",
    );
    let keys = program
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Define(key) => Some(String::from_utf16(key).unwrap()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            "0",
            "1",
            "0.000001",
            "1e-7",
            "1e+21",
            "5e-324",
            "1352529997329081.2",
            "1.7976931348623157e+308",
            "Infinity",
            "0",
        ]
    );
}
