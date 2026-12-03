use super::{
    spread_tests::{fixture_for_profile, offset, rejects},
    *,
};
use crate::compiler::{Destination, ExpressionOperandKind, TransferKind};

const PROFILE: ScriptProfile = ScriptProfile::ObjectMethods;

#[test]
fn immutable_computed_key_resists_same_shape_replacement() {
    let (mut bytes, code, ops) = fixture_for_profile("({ ['x']: (null, 1) });", PROFILE);
    let null = code + offset(&ops, |op| *op == Op::Null);
    assert_eq!(&bytes[null..null + 2], &[0x11, 0x23]);
    bytes[null..null + 2].swap(0, 1);
    rejects(&bytes);
}

#[test]
fn a_branch_cannot_enter_the_second_opcode_of_the_named_evaluation_pair() {
    let (mut bytes, code, ops) =
        fixture_for_profile("({ [true ? 'x' : 'y']: function () {} });", PROFILE);
    let branch = code + offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let define = offset(&ops, |op| *op == Op::ObjectLiteralDefineComputed);
    bytes[branch + 1..branch + 5].copy_from_slice(&(define as u32).to_le_bytes());
    rejects(&bytes);
}

#[test]
fn await_layout_distinguishes_pending_keys_raw_pairs_canonical_pairs_and_resolved_calls() {
    use ExpressionOperandKind::*;
    for (body, expected) in [
        ("return {[await gate]: 2};", &[][..]),
        ("return {['x']: await gate};", &[(1, PropertyKey)]),
        ("return super[await gate];", &[]),
        (
            "return super[k] = await gate;",
            &[(0, RawSuperBase), (1, RawSuperKey)],
        ),
        (
            "return super[k] += await gate;",
            &[(0, CanonicalSuperBase), (1, PropertyKey)],
        ),
        ("return super.m(await gate);", &[]),
        ("for (super[await gate] in {x:0}) {}", &[(0, ForInYield)]),
        ("for (super[await gate] of [1]) {}", &[(0, ForOfYield)]),
    ] {
        let source = format!("({{async test(gate, k) {{{body}}}}});");
        let artifact = compile_artifact_for_profile(&source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        let program = load_artifact(artifact.bytes()).unwrap();
        let method = &program.functions()[0];
        let site = method.ops.iter().position(|op| *op == Op::Await).unwrap();
        let layout = program.await_site(1, site).unwrap();
        assert_eq!(&layout.expression_operands, expected, "{source}");
        if let Some(finish) = method
            .ops
            .iter()
            .position(|op| matches!(op, Op::SuperFinish(0)))
        {
            assert_eq!(
                program.super_key_is_canonical(1, finish),
                body.contains("+=")
            );
        }
    }
}

#[test]
fn forged_loop_head_cannot_replace_yield_or_use_an_expression_pair() {
    use Op::*;
    let ops = [
        EnterScope(vec![]), // 0
        Object,
        ForInAcquire(12),
        ForInStep,
        SuperHeadBegin,
        Nop,
        Nop,
        String("key".encode_utf16().collect()), // 7
        SuperReference(1),
        SuperFinish(3),
        ReceiveTransfer(0, TransferKind::Continue),
        ForInRepeat,
        ReceiveTransfer(1, TransferKind::Break), // 12
        Undefined,
        ReturnFunction,
    ];
    let destinations = [
        Destination {
            offset: 10,
            scope: 0,
            operands: 0,
            completions: 1,
            accumulator: None,
        },
        Destination {
            offset: 12,
            scope: 0,
            operands: 0,
            completions: 0,
            accumulator: None,
        },
    ];
    let verify = |ops: &[Op]| {
        protected_flow::verify(
            ops,
            &[],
            &destinations,
            protected_flow::FunctionContext {
                public_class_elements: false,
                private_lexical_scopes: None,
                index: 1,
                functions: 1,
                is_async: false,
                is_generator: false,
                has_templates: false,
                has_patterns: true,
                has_assignment_patterns: false,
                has_spread: true,
                has_object_rest_spread: true,
                has_object_methods: true,
                has_base_classes: false,
                has_derived_classes: false,
                derived_receiver: false,
                has_home: true,
                formals: None,
                parameters: &[],
            },
            None,
            &mut protected_flow::MAX_STATES.clone(),
        )
    };
    verify(&ops).unwrap();

    let mut same_shape = ops.clone();
    same_shape[5] = Pop;
    same_shape[6] = Null;
    assert!(matches!(verify(&same_shape), Err(WireError::ControlFlow)));

    let mut expression_pair = ops.clone();
    expression_pair[8] = SuperReference(0);
    assert!(matches!(
        verify(&expression_pair),
        Err(WireError::ControlFlow)
    ));

    let mut outside = ops.clone();
    outside[4] = Nop;
    assert!(matches!(verify(&outside), Err(WireError::ControlFlow)));

    let mut escaped = ops;
    escaped[5] = Jump(10);
    assert!(matches!(verify(&escaped), Err(WireError::ControlFlow)));
}
