use super::{
    spread_tests::{fixture_for_profile, offset, rejects},
    *,
};
use crate::compiler::{Binary, ExpressionOperandKind::*};

const PROFILE: ScriptProfile = ScriptProfile::Exponentiation;

#[test]
fn predecessor_rejects_each_new_encoding_even_in_dead_code() {
    let predecessor = ScriptProfile::Coalescing;
    let (old, _, _) = fixture_for_profile("1;", predecessor);
    let source = "true ? 1 + (2 + (3 + 4)) : o[k] **= 3;";
    let (mut bytes, code, ops) = fixture_for_profile(source, PROFILE);
    assert_eq!(&bytes[8..20], &[1, 0, 21, 0, 1, 0, 0, 0, 255, 255, 31, 0]);
    for (predicate, encoding) in [
        (
            (|op: &Op| *op == Op::Binary(Binary::Exponentiate)) as fn(&Op) -> bool,
            &[0x25, 15][..],
        ),
        (|op| *op == Op::GetMemberReference, &[0x69]),
        (|op| *op == Op::SetMemberReference, &[0x6a]),
    ] {
        let instruction = offset(&ops, predicate);
        assert_eq!(&bytes[code + instruction..][..encoding.len()], encoding);
        assert_eq!(
            decode_code(encoding, &[], &mut 0, predecessor),
            Err(WireError::Incompatible)
        );
        let op = &ops.iter().find(|(_, op)| predicate(op)).unwrap().1;
        assert_eq!(
            encode_code(std::slice::from_ref(op), &BTreeMap::new(), predecessor),
            Err(WireError::Incompatible)
        );
    }
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    bytes[code + branch - 1] = 0x3d; // Replace condition with Nop.
    bytes[code + branch] = 0x26; // Jump to the consequent.
    bytes[code + branch + 1..code + branch + 5]
        .copy_from_slice(&((branch + 5) as u32).to_le_bytes());
    load_artifact(&bytes).unwrap();

    bytes[8..20].copy_from_slice(&old[8..20]);
    assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
}

#[test]
fn ordinary_instructions_cannot_replace_or_duplicate_the_saved_pair() {
    let (bytes, code, ops) = fixture_for_profile("o[k] **= (null, 2);", PROFILE);
    let null = code + offset(&ops, |op| *op == Op::Null);
    assert_eq!(&bytes[null..null + 2], &[0x11, 0x23]);
    let mut forged = bytes.clone();
    // Both versions put an ordinary operand above the pair before Binary.
    // The graft also tries to duplicate the protected key using Dup2.
    forged[null..null + 2].copy_from_slice(&[0x22, 0x23]);
    rejects(&forged);

    let write = code + offset(&ops, |op| *op == Op::SetMemberReference);
    let mut forged = bytes;
    forged[write] = 0x1f; // Ordinary Set has the same operand effect.
    rejects(&forged);
}

#[test]
fn protected_pair_producer_sites_must_agree_at_joins() {
    use Op::*;
    let mut ops = vec![
        EnterScope(vec![]),
        Undefined,
        JumpIfFalse(7),
        Undefined,
        Undefined,
        GetMemberReference,
        Jump(10),
        Undefined,
        Undefined,
        GetMemberReference,
        SetMemberReference,
        ReturnFunction,
    ];
    let verify = |ops: &[Op]| {
        protected_flow::verify(
            ops,
            &[],
            &[],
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
                has_home: false,
                formals: None,
                parameters: &[],
            },
            None,
            &mut protected_flow::MAX_STATES.clone(),
        )
    };
    assert!(matches!(verify(&ops), Err(WireError::ControlFlow)));
    ops[2] = JumpIfFalse(3);
    verify(&ops).unwrap();
}

#[test]
fn awaiting_the_rhs_preserves_nested_pairs_and_the_old_values() {
    let source = "
        async function f(o, p, gate) {
            try { return o[await gate] **= p.x **= await gate; }
            finally {}
        }
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let awaits: Vec<_> = program.functions()[0]
        .ops
        .iter()
        .enumerate()
        .filter(|(_, op)| **op == Op::Await)
        .map(|(pc, _)| program.await_site(1, pc).unwrap())
        .collect();
    assert_eq!(awaits.len(), 2);
    assert!(awaits[0].expression_operands.is_empty());
    assert_eq!(awaits[0].operand_count, 1);
    assert_eq!(
        awaits[1].expression_operands,
        [
            (0, MemberReceiver),
            (1, MemberKey),
            (3, MemberReceiver),
            (4, MemberKey)
        ]
    );
    assert_eq!(awaits[1].operand_count, 6);
    assert_eq!(awaits[1].active_regions.len(), 1);
}
