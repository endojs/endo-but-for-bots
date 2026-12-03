use std::collections::BTreeMap;

use crate::{
    compiler::ExpressionOperandKind::*,
    program_wire::{
        compile_artifact_for_profile, decode_code, encode_code, load_artifact, ScriptProfile,
    },
};

use super::super::{verify, FunctionContext, Op, VerifiedFlow, WireError, MAX_STATES};

const PROFILE: ScriptProfile = ScriptProfile::OptionalChainsAndLogicalAssignment;

fn verify_ops(ops: &[Op], has_home: bool) -> Result<VerifiedFlow, WireError> {
    verify(
        ops,
        &[],
        &[],
        FunctionContext {
            public_class_elements: true,
            private_lexical_scopes: None,
            index: 1,
            functions: 1,
            is_async: false,
            is_generator: false,
            has_templates: true,
            has_patterns: true,
            has_assignment_patterns: false,
            has_spread: true,
            has_object_rest_spread: true,
            has_object_methods: true,
            has_base_classes: true,
            has_derived_classes: true,
            derived_receiver: false,
            has_home,
            formals: None,
            parameters: &[],
        },
        None,
        &mut MAX_STATES.clone(),
    )
}

#[test]
fn logical_opcode_has_exact_bytes_and_profile_gate() {
    use Op::*;
    for mode in 0..=8 {
        let branch = LogicalMemberBranch { mode, target: 1 };
        let (code, _) = encode_code(&[branch.clone(), Nop], &BTreeMap::new(), PROFILE).unwrap();
        assert_eq!(&code[..6], &[0x84, mode, 6, 0, 0, 0]);
        assert_eq!(
            decode_code(&code, &[], &mut 0, PROFILE).unwrap().0,
            [branch.clone(), Nop]
        );
        let previous = ScriptProfile::PrivateClassElements;
        assert_eq!(
            decode_code(&code, &[], &mut 0, previous),
            Err(WireError::Incompatible)
        );
        assert_eq!(
            encode_code(&[branch, Nop], &BTreeMap::new(), previous),
            Err(WireError::Incompatible)
        );
        let mut invalid = code;
        invalid[1] = 9;
        assert_eq!(
            decode_code(&invalid, &[], &mut 0, PROFILE),
            Err(WireError::Format)
        );
        invalid[1] = mode;
        invalid[2] = 1;
        assert_eq!(
            decode_code(&invalid, &[], &mut 0, PROFILE),
            Err(WireError::ControlFlow)
        );
    }
}

#[test]
fn disconnected_nested_arms_require_the_exact_setter_and_shape() {
    use Op::*;
    let mut ops = vec![
        EnterScope(vec![]),
        Undefined,
        ReturnFunction,
        Undefined,
        Undefined,
        GetMemberReference,
        LogicalMemberBranch {
            mode: 0,
            target: 16,
        },
        Undefined,
        Undefined,
        GetMemberReference,
        LogicalMemberBranch {
            mode: 2,
            target: 14,
        },
        Undefined,
        Nop,
        SetMemberReference,
        Nop,
        SetMemberReference,
        ReturnFunction,
    ];
    verify_ops(&ops, false).unwrap();
    ops[12] = Dup;
    assert!(matches!(
        verify_ops(&ops, false),
        Err(WireError::ControlFlow)
    ));
    ops[12] = Jump(14);
    assert!(matches!(
        verify_ops(&ops, false),
        Err(WireError::ControlFlow)
    ));
    ops[12] = Nop;
    ops[13] = Set;
    assert!(matches!(
        verify_ops(&ops, false),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn private_logical_reader_and_setter_have_sequential_ingress() {
    use Op::*;
    let name: Vec<u16> = "slot".encode_utf16().collect();
    let mut ops = vec![
        EnterScope(vec![]),
        Undefined,
        Dup,
        PrivateGet(name.clone()),
        LogicalMemberBranch { mode: 7, target: 8 },
        Undefined,
        Nop,
        PrivateSet { name, mode: 0 },
        ReturnFunction,
        // Even disconnected ordinary branches cannot enter these instructions.
        Jump(2),
    ];
    verify_ops(&ops, false).unwrap();
    for target in [3, 4, 7] {
        ops[9] = Jump(target);
        assert!(matches!(
            verify_ops(&ops, false),
            Err(WireError::ControlFlow)
        ));
    }
    ops[9] = Jump(2);
    ops[2] = Undefined;
    assert!(matches!(
        verify_ops(&ops, false),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn disconnected_super_requires_a_canonical_non_head_pair() {
    use Op::*;
    let mut ops = vec![
        EnterScope(vec![]),
        Undefined,
        ReturnFunction,
        Undefined,
        SuperReference(0),
        SuperGet(2),
        LogicalMemberBranch {
            mode: 5,
            target: 10,
        },
        Undefined,
        Nop,
        SuperFinish(0),
        ReturnFunction,
    ];
    verify_ops(&ops, true).unwrap();
    assert!(matches!(
        verify_ops(&ops, false),
        Err(WireError::ControlFlow)
    ));
    ops[4] = Nop;
    assert!(matches!(
        verify_ops(&ops, true),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn suspension_projects_public_super_and_private_references() {
    use Op::*;
    let source = "
        class C {
            #x;
            async f(o, gate) {
                return o.x &&= super.y ||= this.#x ??= await gate;
            }
        }
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let (entry, pc) = program
        .functions()
        .iter()
        .enumerate()
        .find_map(|(entry, f)| {
            f.ops
                .iter()
                .position(|op| *op == Await)
                .map(|pc| (entry + 1, pc))
        })
        .unwrap();
    let site = program.await_site(entry, pc).unwrap();
    assert_eq!(site.operand_count, 5);
    assert_eq!(
        site.expression_operands,
        [
            (0, MemberReceiver),
            (1, MemberKey),
            (2, CanonicalSuperBase),
            (3, PropertyKey),
            (4, PrivateLogicalReceiver),
        ]
    );
}

#[test]
fn logical_references_share_the_operand_and_region_bounds() {
    use Op::*;

    let nested = |depth| {
        let mut ops = vec![EnterScope(vec![])];
        let mut branches = Vec::new();
        for _ in 0..depth {
            ops.extend([Undefined, Undefined, GetMemberReference]);
            branches.push(ops.len());
            ops.push(Nop);
        }
        ops.push(Undefined);
        for branch in branches.into_iter().rev() {
            ops.extend([Nop, SetMemberReference]);
            ops[branch] = LogicalMemberBranch {
                mode: 2,
                target: ops.len() as u32,
            };
        }
        ops.push(ReturnFunction);
        ops
    };
    verify_ops(&nested(256), false).unwrap();
    assert!(matches!(
        verify_ops(&nested(257), false),
        Err(WireError::Bounds)
    ));

    let wide = |prefix| {
        let mut ops = vec![EnterScope(vec![])];
        ops.extend(std::iter::repeat_n(Undefined, prefix + 2));
        ops.push(GetMemberReference);
        let target = (ops.len() + 4) as u32;
        ops.extend([
            LogicalMemberBranch { mode: 0, target },
            Undefined,
            Nop,
            SetMemberReference,
        ]);
        ops.extend(std::iter::repeat_n(Pop, prefix));
        ops.push(ReturnFunction);
        ops
    };
    assert_eq!(verify_ops(&wide(1021), false).unwrap().max_operands, 1024);
    assert!(matches!(
        verify_ops(&wide(1022), false),
        Err(WireError::Bounds)
    ));
}
