use super::*;
use crate::compiler::SpreadKind;

fn fixture(source: &str) -> (Vec<u8>, usize, Vec<(u32, Op)>) {
    fixture_for_profile(source, ScriptProfile::IterableSpread)
}

pub(super) fn fixture_for_profile(
    source: &str,
    profile: ScriptProfile,
) -> (Vec<u8>, usize, Vec<(u32, Op)>) {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    let bytes = artifact.bytes().to_vec();
    let mut reader = Reader(&bytes[56..]);
    let mut constants = reader.section().unwrap();
    let table: Vec<&[u8]> = (0..constants.u32().unwrap())
        .map(|_| {
            let initial = constants.0;
            match constants.byte().unwrap() {
                1 => {
                    constants.take(8).unwrap();
                }
                2 => {
                    let units = constants.u32().unwrap() as usize;
                    constants.take(units * 2).unwrap();
                }
                _ => unreachable!(),
            }
            &initial[..initial.len() - constants.0.len()]
        })
        .collect();
    let mut functions = reader.section().unwrap();
    assert!(functions.u32().unwrap() >= 1);
    assert_eq!(functions.u32().unwrap(), 0);
    let len = functions.u32().unwrap() as usize;
    reader.section().unwrap();
    let code = reader.section().unwrap().0;
    let code_offset = bytes.len() - code.len();
    let (ops, offsets) =
        decode_code(&code[..len], &table, &mut MAX_BYTES.clone(), profile).unwrap();
    (bytes, code_offset, offsets.into_iter().zip(ops).collect())
}

pub(super) fn offset(ops: &[(u32, Op)], predicate: impl Fn(&Op) -> bool) -> usize {
    ops.iter().find(|(_, op)| predicate(op)).unwrap().0 as usize
}

#[track_caller]
pub(super) fn rejects(bytes: &[u8]) {
    assert!(matches!(load_artifact(bytes), Err(WireError::ControlFlow)));
}

#[test]
fn immutable_artifact_rejects_same_shape_pop_below_spread_floor() {
    let (mut bytes, code, ops) = fixture("1 + [(8, 9), ...[]];");
    let number = code + offset(&ops, |op| *op == Op::Number(8.0));
    assert_eq!(bytes[number], 1);
    assert_eq!(bytes[number + 5], 0x23);
    // Move Pop before Number. The forbidden pop replaces the live Number
    // below the builder with a Number of the same kind and restores the height.
    bytes[number..number + 6].rotate_right(1);
    rejects(&bytes);
}

#[test]
fn immutable_artifact_rejects_same_shape_peeks_below_spread_floor() {
    let (mut single, code, ops) = fixture("1 + [(null, 9), ...[]];");
    let first = code + offset(&ops, |op| *op == Op::Null);
    assert_eq!(&single[first..first + 2], &[0x11, 0x23]);
    single[first] = 0x21; // Dup has the same net height change.
    rejects(&single);

    let (mut pair, code, ops) = fixture("1 + (2 + [(null === null, 9), ...[]]);");
    let first = code + offset(&ops, |op| *op == Op::Null);
    assert_eq!(&pair[first..first + 2], &[0x11, 0x11]);
    pair[first..first + 2].copy_from_slice(&[0x22, 0x3d]); // Dup2; Nop
    rejects(&pair);
}

#[test]
fn immutable_artifact_checks_spread_members_and_branch_paths_in_dead_code() {
    let (bytes, code, ops) = fixture("true ? 1 : (false ? 2 : [...[]]);");
    let branch = code + offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let begin = offset(&ops, |op| matches!(op, Op::SpreadBegin(..)));
    let direct_iterate = offset(&ops, |op| *op == Op::SpreadIterate);
    let mut dead = bytes.clone();
    // Jump to the live first branch and leave the spread interval unreachable.
    dead[branch] = 0x26;
    dead[branch + 1..branch + 5].copy_from_slice(&((branch - code + 5) as u32).to_le_bytes());
    // The unconditional jump no longer consumes the condition. Replace it
    // with Nop so all reachable states and the original depth still agree.
    let condition = code + offset(&ops, |op| *op == Op::Bool(true));
    dead[condition] = 0x3d;
    // The declared maximum operand height is one in both bodies.
    load_artifact(&dead).unwrap();
    let mut missing_iterate = dead.clone();
    missing_iterate[code + direct_iterate] = 0x57;
    rejects(&missing_iterate);
    let mut ingress = dead.clone();
    let dead_branch = code
        + ops
            .iter()
            .filter(|(_, op)| matches!(op, Op::JumpIfFalse(_)))
            .nth(1)
            .unwrap()
            .0 as usize;
    ingress[dead_branch + 1..dead_branch + 5]
        .copy_from_slice(&(direct_iterate as u32).to_le_bytes());
    rejects(&ingress);
    let mut invalid_kind = dead.clone();
    invalid_kind[code + begin + 1] = 3;
    assert!(load_artifact(&invalid_kind).is_err());
    let mut invalid_end = dead;
    invalid_end[code + begin + 2..code + begin + 6]
        .copy_from_slice(&(direct_iterate as u32).to_le_bytes());
    rejects(&invalid_end);
}

#[test]
fn spread_floor_counts_peeks_and_nested_opening_groups() {
    use Op::*;
    let bad_bodies: &[&[Op]] = &[
        &[Dup, Pop],
        &[Dup2, Pop, Pop],
        &[
            SpreadBegin(SpreadKind::Call, 7),
            Array(0),
            SpreadIterate,
            SpreadEnd,
            Pop,
        ],
    ];
    for body in bad_bodies {
        let end = 4 + body.len() + 2;
        let mut ops = vec![
            EnterScope(vec![]),
            Number(1.0),
            Number(2.0),
            SpreadBegin(SpreadKind::Array, end as u32),
        ];
        ops.extend_from_slice(body);
        ops.extend([
            Array(0),
            SpreadIterate,
            SpreadEnd,
            Pop,
            Pop,
            Pop,
            ReturnScript,
        ]);
        let result = protected_flow::verify(
            &ops,
            &[],
            &[],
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
                has_object_rest_spread: false,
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
        );
        assert!(matches!(result, Err(WireError::ControlFlow)), "{body:?}");
    }
}

#[test]
fn verifier_retains_ordered_builder_bases_at_await() {
    let artifact = compile_artifact_for_profile(
        "async function f(gate) { return 1 + [0, ...[2 + [...await gate]]]; }",
        ScriptProfile::IterableSpread,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let await_pc = program.functions()[0]
        .ops
        .iter()
        .position(|op| *op == Op::Await)
        .unwrap();
    let site = program.await_site(1, await_pc).unwrap();
    // The middle literal uses fixed lowering and keeps its Array operand.
    assert_eq!(site.operand_count, 3);
    assert_eq!(site.active_spreads.len(), 2);
    for (layout, base) in site.active_spreads.iter().zip([1, 3]) {
        assert_eq!(layout.base, base);
        assert_eq!(layout.kind, SpreadKind::Array);
        assert_eq!(
            Some(layout.byte_offset),
            program.spread_begin_offset(1, layout.begin)
        );
        assert!(layout.begin < await_pc && await_pc < layout.end);
    }
}

#[test]
fn exceptional_edge_retires_inner_builder_and_preserves_outer_prefix() {
    use crate::compiler::{Destination, Region, TransferKind};
    use Op::*;

    let mut ops = vec![
        EnterScope(vec![]),                 // 0
        Number(1.0),                        // 1
        SpreadBegin(SpreadKind::Array, 20), // 2: protects the first Number.
        EnterTry(0),                        // 3
        Number(2.0),                        // 4
        SpreadBegin(SpreadKind::Array, 8),  // 5: protects both Numbers.
        Array(0),                           // 6
        SpreadIterate,                      // 7: may throw.
        SpreadEnd,                          // 8: may throw after retirement.
        Pop,                                // 9
        Pop,                                // 10: trim to the try entry on success.
        EndPhase(0),                        // 11
        CatchEntry(0),                      // 12: only the outer Number survives.
        Undefined,                          // 13
        Pop,                                // 14
        EndPhase(0),                        // 15
        Jump(17),                           // 16: skip the separate Break sink normally.
        Array(0),                           // 17
        SpreadIterate,                      // 18
        SpreadHoles(1),                     // 19
        SpreadEnd,                          // 20
        Pop,                                // 21
        Pop,                                // 22
        ReturnScript,                       // 23
    ];
    let region = Region {
        try_entry: 3,
        catch_entry: Some(12),
        finally_entry: None,
        end: 16,
        binding: None,
        patterned_catch: false,
        parent: None,
    };
    let context = protected_flow::FunctionContext {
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
        has_object_rest_spread: false,
        has_object_methods: false,
        has_base_classes: false,
        has_derived_classes: false,
        derived_receiver: false,
        has_home: false,
        formals: None,
        parameters: &[],
    };
    protected_flow::verify(
        &ops,
        std::slice::from_ref(&region),
        &[],
        context,
        None,
        &mut protected_flow::MAX_STATES.clone(),
    )
    .unwrap();

    // A transfer out of the inner builder still cannot request trimming a
    // live operand from the outer builder's immutable prefix.
    ops[6] = Break(0);
    ops[16] = ReceiveTransfer(0, TransferKind::Break);
    let destination = Destination {
        offset: 16,
        scope: 0,
        operands: 0,
        completions: 0,
        accumulator: None,
    };
    assert!(matches!(
        protected_flow::verify(
            &ops,
            &[region],
            &[destination],
            context,
            None,
            &mut protected_flow::MAX_STATES.clone(),
        ),
        Err(WireError::ControlFlow),
    ));
}
