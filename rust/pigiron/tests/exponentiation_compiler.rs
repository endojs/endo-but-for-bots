use pigiron::{
    compiler::{compile_script_for_profile, Binary, CompileError, Op, ScriptProfile, UpdateMode},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

const PROFILE: ScriptProfile = ScriptProfile::Exponentiation;
const POWER: Op = Op::Binary(Binary::Exponentiate);

#[test]
fn parses_right_association_above_multiplication_and_below_update() {
    let program =
        compile_script_for_profile("2 * 3 ** 4 ** 5; ++x ** y--; (-2) ** -2;", PROFILE).unwrap();
    let ops = program.ops();
    assert!(ops.windows(7).any(|ops| ops
        == [
            Op::Number(2.0),
            Op::Number(3.0),
            Op::Number(4.0),
            Op::Number(5.0),
            POWER,
            POWER,
            Op::Binary(Binary::Multiply),
        ]));
    assert!(ops.windows(3).any(|ops| ops
        == [
            Op::UpdateName(UpdateMode::PrefixIncrement, "x".into()),
            Op::UpdateName(UpdateMode::PostfixDecrement, "y".into()),
            POWER,
        ]));
    for source in [
        "async function f() { return (await x) ** y ** await z; }",
        "async function f() { return ((await x).a) ** y; }",
        "(delete o.x) ** y",
        "(!x).y ** z",
        "({ [2 ** 3]: 1 })",
        "2 ** -3 * 4",
        "2 ** -(3 ** 4)",
        "(x) **= y",
        "(o[k]) **= y",
    ] {
        compile_script_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn rejects_ungrouped_unary_bases_and_invalid_compound_assignment_targets() {
    for source in [
        "-2 ** 2",
        "+x ** y",
        "!x ** y",
        "~x ** y",
        "typeof x ** y",
        "void x ** y",
        "delete o.x ** y",
        "({ f() { return delete super.x ** y; } })",
        "async function f() { return await x ** y; }",
        "x ** -y ** z",
        "x ** ~y ** z",
        "x ** (typeof y ** z)",
        "x ** !++y ** z",
        "eval **= x",
        "~x **= y",
        "delete o.x **= y",
        "(arguments) **= x",
        "f() **= x",
        "(f()) **= x",
        "[a] **= x",
        "([a]) **= x",
        "({a} **= x)",
        "({a}) **= x",
        "x ** y **= z",
        "(x ** y) **= z",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::ExponentiationSyntax)
            ),
            "{source}",
        );
    }
}

#[test]
fn retains_the_correct_reference_across_rhs_evaluation() {
    let source = "
        x **= y **= z;
        o.dot **= y;
        o[k] **= y;
        ({
            async m() {
                super.x **= await y;
                super[k] **= o[await k] **= await y;
            }
        });
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    assert!(program.ops().windows(7).any(|ops| ops
        == [
            Op::Load("x".into()),
            Op::Load("y".into()),
            Op::Load("z".into()),
            POWER,
            Op::Store("y".into()),
            POWER,
            Op::Store("x".into()),
        ]));
    for key in [
        Op::String("dot".encode_utf16().collect()),
        Op::Load("k".into()),
    ] {
        assert!(program.ops().windows(6).any(|ops| ops
            == [
                Op::Load("o".into()),
                key.clone(),
                Op::GetMemberReference,
                Op::Load("y".into()),
                POWER,
                Op::SetMemberReference,
            ]));
    }
    let method = &program.functions()[0].ops;
    assert!(method.windows(7).any(|ops| ops
        == [
            Op::String("x".encode_utf16().collect()),
            Op::SuperReference(0),
            Op::SuperGet(2),
            Op::Load("y".into()),
            Op::Await,
            POWER,
            Op::SuperFinish(0),
        ]));
    assert!(method.windows(13).any(|ops| ops
        == [
            Op::Load("k".into()),
            Op::SuperReference(0),
            Op::SuperGet(2),
            Op::Load("o".into()),
            Op::Load("k".into()),
            Op::Await,
            Op::GetMemberReference,
            Op::Load("y".into()),
            Op::Await,
            POWER,
            Op::SetMemberReference,
            POWER,
            Op::SuperFinish(0),
        ]));
}

#[test]
fn compound_assignment_does_not_infer_an_anonymous_function_name() {
    let program =
        compile_script_for_profile("x **= function () {}; x = function () {};", PROFILE).unwrap();
    assert!(program.functions()[0].name.is_empty());
    assert_eq!(program.functions()[1].name, [b'x' as u16]);
}

#[test]
fn preserves_feature_gates_and_source_limits() {
    for (source, profile) in [
        ("x ** y", ScriptProfile::Coalescing),
        ("x **= y", ScriptProfile::Coalescing),
        ("~x", PROFILE),
        ("2 ** ~x", PROFILE),
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, profile),
                Err(CompileError::Unsupported)
            ),
            "{source}",
        );
    }
    let deep = "x ** ".repeat(100) + "x";
    assert!(matches!(
        compile_script_for_profile(&deep, PROFILE),
        Err(CompileError::SourceLimit)
    ));
}
