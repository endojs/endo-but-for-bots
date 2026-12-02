use pigiron::compiler::{compile_script_for_profile, Binary, CompileError, Op, ScriptProfile};

const PROFILE: ScriptProfile = ScriptProfile::Bitwise;

#[test]
fn composes_precedence_assignment_and_coalescing() {
    use Binary::*;
    let program = compile_script_for_profile(
        "a | b ^ c & d == e < f << g + h * i ** j; x <<= y >>>= z; a ?? b | c;",
        PROFILE,
    )
    .unwrap();
    let operators: Vec<_> = program
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Binary(op) => Some(*op),
            _ => None,
        })
        .collect();
    assert_eq!(
        operators,
        [
            Exponentiate,
            Multiply,
            Add,
            ShiftLeft,
            Less,
            Equal,
            BitAnd,
            BitXor,
            BitOr,
            UnsignedShiftRight,
            ShiftLeft,
            BitOr,
        ]
    );
    for source in [
        "(~x) ** y; x ** ~y;",
        "x | y ?? z & w; (x ?? y) || z; x ?? (y && z);",
        "({ [x |= y]: 1 });",
        "(x & y).z >>= 3;",
        "for (i |= (k in o); i < 2; i <<= 1) {}",
        "for (o[k | 1] in items) {}",
        "for (const i of items) { x <<= i; }",
    ] {
        compile_script_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn reports_invalid_targets_without_claiming_optional_chain_support() {
    for source in [
        "eval &= x",
        "(arguments) >>= x",
        "f() ^= x",
        "(f()) >>>= x",
        "o?.x &= 1",
        "(o?.x).y?.z &= 1",
        "(o?.x.y) |= 1",
        "o?.() <<= x",
        "[a] |= x",
        "([a]) <<= x",
        "({a} |= x)",
        "x | y ^= z",
        "(x & y) = z",
        "(x | y) &&= z",
        "++(x << y)",
        "(~x)--",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::BitwiseSyntax)
            ),
            "{source}",
        );
    }
    for source in [
        "(o?.x).y &= 1",
        "((o?.x))[y] &= 1",
        "x &= o?.y",
        "x &&= y",
        "x &= 1n",
        "x | /validButUnsupported/",
        "(class { [x |= y]() {} });",
        "class C { [x |= y]() {} }",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Unsupported)
            ),
            "{source}",
        );
    }
    for source in ["~x ** y", "x ** ~y ** z"] {
        assert!(matches!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::ExponentiationSyntax)
        ));
    }
    for source in ["x ?? y | z && w", "x || y & z ?? w"] {
        assert!(matches!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::CoalescingSyntax)
        ));
    }
    for source in ["~x", "x & y", "x >>>= y", "x ?? y | z"] {
        assert!(matches!(
            compile_script_for_profile(source, ScriptProfile::Exponentiation),
            Err(CompileError::Unsupported)
        ));
    }
}

#[test]
fn lowers_prepared_references_and_skips_anonymous_function_name_inference() {
    let program = compile_script_for_profile(
        "o.dot &= y; o[k] ^= y; ({ async m() { super[k] >>>= await y; } });          x |= function () {}; x = function () {};",
        PROFILE,
    )
    .unwrap();
    for (key, op) in [
        (Op::String("dot".encode_utf16().collect()), Binary::BitAnd),
        (Op::Load("k".into()), Binary::BitXor),
    ] {
        assert!(program.ops().windows(6).any(|ops| ops
            == [
                Op::Load("o".into()),
                key.clone(),
                Op::GetMemberReference,
                Op::Load("y".into()),
                Op::Binary(op),
                Op::SetMemberReference,
            ]));
    }
    assert!(program.functions()[0].ops.windows(7).any(|ops| ops
        == [
            Op::Load("k".into()),
            Op::SuperReference(0),
            Op::SuperGet(2),
            Op::Load("y".into()),
            Op::Await,
            Op::Binary(Binary::UnsignedShiftRight),
            Op::SuperFinish(0),
        ]));
    assert!(program.functions()[1].name.is_empty());
    assert_eq!(program.functions()[2].name, [u16::from(b'x')]);
}
