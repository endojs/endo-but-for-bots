use super::{
    spread_tests::{fixture_for_profile, offset, rejects},
    *,
};
use crate::compiler::ExpressionOperandKind;

const PROFILE: ScriptProfile = ScriptProfile::Coalescing;

fn retarget(bytes: &mut [u8], position: usize, target: usize) {
    bytes[position + 1..position + 5].copy_from_slice(&(target as u32).to_le_bytes());
}

#[test]
fn coalescing_wire_has_exact_tuple_branch_and_fallback() {
    let source = "null ?? false;";
    let (bytes, code, ops) = fixture_for_profile(source, PROFILE);
    assert_eq!(&bytes[8..20], &[1, 0, 20, 0, 1, 0, 0, 0, 255, 255, 15, 0]);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfNotNullish(_)));
    let join = offset(&ops, |op| *op == Op::SetCompletion);
    assert_eq!((branch, join), (14, 21));
    assert_eq!(
        &bytes[code + branch - 1..code + join],
        &[0x11, 0x68, 21, 0, 0, 0, 0x23, 0x12]
    );
    assert_eq!(
        compile_artifact_for_profile(source, PROFILE)
            .unwrap()
            .bytes(),
        bytes
    );
    load_artifact(&bytes).unwrap();

    let predecessor = ScriptProfile::GuestSymbols;
    let control = "null || false;";
    let (old, _, _) = fixture_for_profile(control, predecessor);
    let (new, _, _) = fixture_for_profile(control, PROFILE);
    assert_eq!(&old[8..20], &[1, 0, 19, 0, 1, 0, 0, 0, 255, 255, 7, 0]);
    assert_eq!(&old[20..24], &new[20..24]);
    assert_ne!(&old[24..56], &new[24..56]);
    assert_eq!(&old[56..], &new[56..]);
    load_artifact(&old).unwrap();
    assert!(compile_artifact_for_profile(source, predecessor).is_err());

    let mut wrong = bytes.clone();
    for index in [10, 18] {
        wrong[index] = old[index];
        assert!(matches!(
            load_artifact(&wrong),
            Err(WireError::Incompatible)
        ));
        wrong[index] = bytes[index];
    }
    wrong[8..20].copy_from_slice(&old[8..20]);
    assert!(matches!(
        load_artifact(&wrong),
        Err(WireError::Incompatible)
    ));
}

#[test]
fn coalescing_branch_rejects_invalid_boundaries_and_operand_shapes() {
    let (bytes, code, ops) = fixture_for_profile("null ?? false;", PROFILE);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfNotNullish(_)));
    for target in [0, branch - 1, branch + 1, bytes.len() - code] {
        let mut invalid = bytes.clone();
        retarget(&mut invalid, code + branch, target);
        rejects(&invalid);
    }

    let mut underflow = bytes;
    underflow[code + branch - 1] = 0x3d; // Nop
    rejects(&underflow);

    let (mut unequal_join, code, _) = fixture_for_profile("null ?? false;", PROFILE);
    unequal_join[code + branch + 5] = 0x3d; // Keep the null on the fallback.
    rejects(&unequal_join);

    // Retarget the branch to itself with a Value. The inherited verifier permits
    // same-layout loops, including a branch that preserves its own operand.
    let (mut same_layout, code, _) = fixture_for_profile("null ?? false;", PROFILE);
    retarget(&mut same_layout, code + branch, branch);
    load_artifact(&same_layout).unwrap();

    for count in 1..5 {
        let code = &[0x68, 0, 0, 0][..count];
        assert!(decode_code(code, &[], &mut 0, PROFILE).is_err());
    }
}

#[test]
fn coalescing_wire_checks_dead_predecessor_and_private_edges() {
    let source = "true ? 1 : (null ?? [...[]]);";
    let (bytes, code, ops) = fixture_for_profile(source, PROFILE);
    let outer = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let inner = offset(&ops, |op| matches!(op, Op::JumpIfNotNullish(_)));
    let builder_member = offset(&ops, |op| *op == Op::SpreadIterate);
    let mut dead = bytes;
    dead[code + outer - 1] = 0x3d; // Nop
    dead[code + outer] = 0x26; // Jump to the consequent, skipping the alternate.
    retarget(&mut dead, code + outer, outer + 5);
    load_artifact(&dead).unwrap();

    let (old, _, _) = fixture_for_profile("null;", ScriptProfile::GuestSymbols);
    let mut predecessor = dead.clone();
    predecessor[8..20].copy_from_slice(&old[8..20]);
    assert!(matches!(
        load_artifact(&predecessor),
        Err(WireError::Incompatible)
    ));

    retarget(&mut dead, code + inner, builder_member);
    rejects(&dead);
}

#[test]
fn coalescing_relocates_hoisted_and_formal_branches_and_preserves_saved_key() {
    let source = "
        null ?? 0;
        function hoisted(x = null ?? 1) { return x ?? 2; }
        async function f(gate) {
            try { return { ['x']: (null ?? await gate) }; }
            finally {}
        }
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let (function, ops) = program
        .functions()
        .iter()
        .enumerate()
        .find(|(_, f)| f.is_async)
        .map(|(index, f)| (index + 1, &f.ops))
        .unwrap();
    let site = ops.iter().position(|op| *op == Op::Await).unwrap();
    let layout = program.await_site(function, site).unwrap();
    assert_eq!(
        layout.expression_operands,
        [(1, ExpressionOperandKind::PropertyKey)]
    );
    assert_eq!(layout.active_regions.len(), 1);
}

#[test]
fn coalescing_cannot_test_private_roles_or_cross_protected_regions() {
    for source in [
        "1 + [null ?? 2, ...[]];",
        "({ ['x']: (null ?? 2) });",
        "let { x = null ?? 2 } = {};",
    ] {
        let (mut bytes, code, ops) = fixture_for_profile(source, PROFILE);
        let branch = offset(&ops, |op| matches!(op, Op::JumpIfNotNullish(_)));
        // The live ordinary operand is the last Null before the branch. Remove
        // it so a candidate would have to borrow from the inherited layout.
        assert_eq!(bytes[code + branch - 1], 0x11);
        bytes[code + branch - 1] = 0x3d;
        bytes[code + branch + 5] = 0x3d; // Keep the inherited layout.
        retarget(&mut bytes, code + branch, branch + 5);
        rejects(&bytes);
        bytes[code + branch..code + branch + 5].fill(0x3d);
        load_artifact(&bytes).unwrap();
    }

    let (bytes, code, ops) =
        fixture_for_profile("try { null ?? 2; } finally { null ?? 3; }", PROFILE);
    let branches: Vec<_> = ops
        .iter()
        .filter(|(_, op)| matches!(op, Op::JumpIfNotNullish(_)))
        .map(|(offset, _)| *offset as usize)
        .collect();
    for (from, to) in [(branches[0], branches[1]), (branches[1], branches[0])] {
        let mut invalid = bytes.clone();
        retarget(&mut invalid, code + from, to);
        rejects(&invalid);
    }
}

#[test]
fn coalescing_cannot_test_a_value_below_the_protected_floor() {
    let (mut bytes, code, ops) =
        fixture_for_profile("null; try { null ?? 2; } finally {} null + 2;", PROFILE);
    let completion = offset(&ops, |op| *op == Op::SetCompletion);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfNotNullish(_)));
    let last_null = ops.iter().rfind(|(_, op)| *op == Op::Null).unwrap().0 as usize;

    // Retain the first null through the protected phase, then use it as the
    // last addition's left operand. The branch has only the protected value
    // available, but the subsequent fallback expression has a valid layout.
    for position in [completion, branch - 1, branch + 5, last_null] {
        bytes[code + position] = 0x3d;
    }
    retarget(&mut bytes, code + branch, branch + 5);
    rejects(&bytes);
    bytes[code + branch..code + branch + 5].fill(0x3d);
    load_artifact(&bytes).unwrap();
}
