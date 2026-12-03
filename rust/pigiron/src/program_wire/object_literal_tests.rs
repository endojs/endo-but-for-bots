use super::{
    spread_tests::{fixture_for_profile, offset, rejects},
    *,
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectRestSpread;

#[test]
fn immutable_artifact_rejects_same_shape_literal_target_substitution() {
    let (mut bytes, code, ops) = fixture_for_profile("({...null, a: ({}, 9)});", PROFILE);
    let object = code + offset(&ops, |op| *op == Op::Object);
    assert_eq!(&bytes[object..object + 2], &[0x1b, 0x23]);
    // The mutated instructions replace an Object with an Object and leave
    // the same ordinary stack heights before and after the pair.
    bytes[object..object + 2].swap(0, 1);
    rejects(&bytes);
}

#[test]
fn dead_literal_regions_check_direct_members_and_branch_ingress() {
    let (mut bytes, code, ops) = fixture_for_profile(
        "true ? ({keep: null}) : (false ? ({}) : ({__proto__: null, ...null}));",
        PROFILE,
    );
    let branch = code + offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    bytes[branch] = 0x26; // Jump
    bytes[branch + 1..branch + 5].copy_from_slice(&((branch - code + 5) as u32).to_le_bytes());
    bytes[code + offset(&ops, |op| *op == Op::Bool(true))] = 0x3d; // Nop
                                                                   // The reachable fixed literal and the private literal have the same peak.
    load_artifact(&bytes).unwrap();
    let mut condition = bytes.clone();
    let setters = offset(&ops, |op| *op == Op::ObjectLiteralSetPrototype);
    let spread = offset(&ops, |op| *op == Op::ObjectLiteralSpread);
    condition[code + spread] = 0x5e; // Second direct prototype setter.
    rejects(&condition);

    let dead_branch = code
        + ops
            .iter()
            .filter(|(_, op)| matches!(op, Op::JumpIfFalse(_)))
            .nth(1)
            .unwrap()
            .0 as usize;
    let mut ingress = bytes.clone();
    ingress[dead_branch + 1..dead_branch + 5].copy_from_slice(&(setters as u32).to_le_bytes());
    rejects(&ingress);

    let begin = code + offset(&ops, |op| matches!(op, Op::ObjectLiteralBegin(_)));
    bytes[begin + 1..begin + 5].copy_from_slice(&(setters as u32).to_le_bytes());
    rejects(&bytes);
}

#[test]
fn await_tracks_nested_literal_positions_and_iterable_builder_floors() {
    let artifact = compile_artifact_for_profile(
        "async function f(gate) { return [...[0], {...{}, extra: [...[1], {...await gate}]}]; }",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let await_pc = program.functions()[0]
        .ops
        .iter()
        .position(|op| *op == Op::Await)
        .unwrap();
    let site = program.await_site(1, await_pc).unwrap();
    assert_eq!(site.operand_count, 2);
    assert_eq!(site.active_spreads.len(), 2);
    assert_eq!(site.active_object_literals.len(), 2);
    for (role, position) in site.active_object_literals.iter().zip([0, 1]) {
        assert_eq!(role.operand, position);
        assert!(role.begin < await_pc && await_pc < role.end);
        assert_eq!(
            Some(role.byte_offset),
            program.object_literal_begin_offset(1, role.begin)
        );
    }
}

fn verify(
    ops: &[Op],
    regions: &[crate::compiler::Region],
    destinations: &[crate::compiler::Destination],
) -> Result<protected_flow::VerifiedFlow, WireError> {
    protected_flow::verify(
        ops,
        regions,
        destinations,
        protected_flow::FunctionContext {
            public_class_elements: false,
            private_lexical_scopes: None,
            index: 0,
            functions: 0,
            is_async: false,
            is_generator: false,
            has_templates: false,
            has_patterns: true,
            has_assignment_patterns: false,
            has_spread: true,
            has_object_rest_spread: true,
            has_object_methods: false,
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
}

#[test]
fn exceptional_edges_preserve_outer_literal_and_discard_departed_target_slots() {
    use crate::compiler::{Destination, Region, TransferKind};
    use Op::*;
    let mut ops = [
        EnterScope(vec![]),     // 0
        ObjectLiteralBegin(15), // 1
        EnterTry(0),            // 2
        ObjectLiteralBegin(6),  // 3
        Null,                   // 4
        ObjectLiteralSpread,    // 5: may leave the nested literal.
        ObjectLiteralEnd,       // 6
        Pop,                    // 7
        EndPhase(0),            // 8
        CatchEntry(0),          // 9
        Nop,                    // 10
        EndPhase(0),            // 11
        Nop,                    // 12
        Null,                   // 13
        ObjectLiteralSpread,    // 14
        ObjectLiteralEnd,       // 15
        Pop,                    // 16
        ReturnScript,           // 17
    ];
    let region = Region {
        try_entry: 2,
        catch_entry: Some(9),
        finally_entry: None,
        end: 12,
        binding: None,
        patterned_catch: false,
        parent: None,
    };
    verify(&ops, std::slice::from_ref(&region), &[]).unwrap();
    ops[4] = Break(0);
    ops[12] = ReceiveTransfer(0, TransferKind::Break);
    let destination = Destination {
        offset: 12,
        scope: 0,
        operands: 0,
        completions: 0,
        accumulator: None,
    };
    assert!(matches!(
        verify(&ops, &[region], &[destination]),
        Err(WireError::ControlFlow)
    ));

    let ops = [
        EnterScope(vec![]),
        ObjectLiteralBegin(6),
        Null,
        ObjectLiteralSpread,
        Break(0),
        Nop,
        ObjectLiteralEnd,
        ReceiveTransfer(0, TransferKind::Break),
        Pop,
        ReturnScript,
    ];
    let destination = Destination {
        offset: 7,
        scope: 0,
        operands: 1, // Retains the departed private target as an ordinary Value.
        completions: 0,
        accumulator: None,
    };
    assert!(matches!(
        verify(&ops, &[], &[destination]),
        Err(WireError::ControlFlow)
    ));
}
