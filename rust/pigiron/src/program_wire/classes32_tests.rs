use super::{
    spread_tests::{fixture_for_profile, offset},
    *,
};

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;

fn set_u32(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

#[test]
fn dead_class_intervals_resist_bad_roles_and_branch_ingress() {
    let (mut dead, code, ops) =
        fixture_for_profile("true ? 1 : (class { [false ? 'm' : 'n']() {} });", PROFILE);
    let first = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let condition = offset(&ops, |op| *op == Op::Bool(true));
    dead[code + condition] = 0x3d; // Nop
    dead[code + first] = 0x26; // Jump
    set_u32(&mut dead, code + first + 1, first + 5);
    load_artifact(&dead).unwrap();

    let begin = offset(&ops, |op| matches!(op, Op::ClassBegin { .. }));
    let inner_branch = ops
        .iter()
        .filter(|(_, op)| matches!(op, Op::JumpIfFalse(_)))
        .nth(1)
        .unwrap()
        .0 as usize;
    let key = offset(&ops, |op| *op == Op::ClassKey);
    let member = offset(&ops, |op| matches!(op, Op::ClassMethod { .. }));
    let end = offset(&ops, |op| *op == Op::ClassEnd);
    for (at, target) in [
        (begin + 1, key),            // End points to a canonical boundary of the wrong kind.
        (begin + 5, 2),              // Begin points to the member role.
        (member + 1, 1),             // Member refers to the constructor role.
        (member + 6, 1),             // A computed member has an unexpected literal.
        (inner_branch + 1, member),  // Computed member must enter via ClassKey.
        (inner_branch + 1, end),     // A branch bypasses member attachment.
        (inner_branch + 1, end + 1), // A branch exits the live builder.
    ] {
        let mut invalid = dead.clone();
        set_u32(&mut invalid, code + at, target);
        assert!(load_artifact(&invalid).is_err(), "{at} -> {target}");
    }
    let mut invalid = dead.clone();
    invalid[code + key] = 0x3d;
    assert!(matches!(
        load_artifact(&invalid),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn class_roles_cannot_be_reused_by_class_or_legacy_creation() {
    let (mut duplicate, code, ops) = fixture_for_profile("(class {}); (class {});", PROFILE);
    let begin = offset(&ops, |op| matches!(op, Op::ClassBegin { .. }));
    set_u32(&mut duplicate, code + begin + 5, 2);
    assert!(matches!(load_artifact(&duplicate), Err(WireError::Format)));

    let (mut legacy, code, ops) = fixture_for_profile("(class {}); (() => {});", PROFILE);
    let legacy_make = offset(&ops, |op| matches!(op, Op::MakeFunction(_)));
    set_u32(&mut legacy, code + legacy_make + 1, 1);
    assert!(matches!(load_artifact(&legacy), Err(WireError::Format)));
}

#[test]
fn reserved_static_and_instance_literal_keys_stay_reserved() {
    for source in [
        "(class { prototype() {} });",
        "(class { static constructor() {} });",
    ] {
        let (mut bytes, code, ops) = fixture_for_profile(source, PROFILE);
        let member = offset(&ops, |op| matches!(op, Op::ClassMethod { .. }));
        bytes[code + member + 5] ^= 1;
        assert!(matches!(load_artifact(&bytes), Err(WireError::Format)));
    }
}

#[test]
fn mode_two_requires_the_private_key_and_sole_define_ingress() {
    let (bytes, code, ops) = fixture_for_profile("({ [true ? 'a' : 'b']: class {} });", PROFILE);
    let begin = offset(&ops, |op| matches!(op, Op::ClassBegin { .. }));
    let key = offset(&ops, |op| *op == Op::ObjectLiteralKey);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let define = offset(&ops, |op| *op == Op::ObjectLiteralDefineComputed);
    assert_eq!(bytes[code + begin + 13], 2);

    let mut unprepared = bytes.clone();
    unprepared[code + key] = 0x3d;
    assert!(matches!(
        load_artifact(&unprepared),
        Err(WireError::ControlFlow)
    ));

    let mut bypass = bytes.clone();
    set_u32(&mut bypass, code + branch + 1, define);
    assert!(matches!(
        load_artifact(&bypass),
        Err(WireError::ControlFlow)
    ));

    let mut wrong_define = bytes;
    wrong_define[code + define] = 0x3d;
    assert!(matches!(
        load_artifact(&wrong_define),
        Err(WireError::ControlFlow)
    ));
}
