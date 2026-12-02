use super::{spread_tests::fixture_for_profile, *};
use crate::compiler::{Binary, Unary};

const PROFILE: ScriptProfile = ScriptProfile::Bitwise;

#[test]
fn exact_bitwise_operands_round_trip_and_reject_the_predecessor() {
    let (bytes, _, _) = fixture_for_profile("~1;", PROFILE);
    assert_eq!(&bytes[8..20], &[1, 0, 22, 0, 1, 0, 0, 0, 255, 255, 63, 0]);
    let cases = [
        (Op::Unary(Unary::BitNot), [0x24, 5]),
        (Op::Binary(Binary::BitAnd), [0x25, 16]),
        (Op::Binary(Binary::BitOr), [0x25, 17]),
        (Op::Binary(Binary::BitXor), [0x25, 18]),
        (Op::Binary(Binary::ShiftLeft), [0x25, 19]),
        (Op::Binary(Binary::ShiftRight), [0x25, 20]),
        (Op::Binary(Binary::UnsignedShiftRight), [0x25, 21]),
    ];
    for (op, encoding) in cases {
        let program = std::slice::from_ref(&op);
        assert_eq!(
            encode_code(program, &BTreeMap::new(), PROFILE).unwrap().0,
            encoding
        );
        assert_eq!(
            decode_code(&encoding, &[], &mut 0, PROFILE).unwrap().0,
            program
        );
        assert_eq!(
            encode_code(program, &BTreeMap::new(), ScriptProfile::Exponentiation),
            Err(WireError::Incompatible)
        );
        assert_eq!(
            decode_code(&encoding, &[], &mut 0, ScriptProfile::Exponentiation),
            Err(WireError::Incompatible)
        );
    }
    for unknown in [[0x24, 6], [0x25, 22]] {
        assert_eq!(
            decode_code(&unknown, &[], &mut 0, PROFILE),
            Err(WireError::Format)
        );
    }
}

#[test]
fn predecessor_relabel_cannot_admit_a_skipped_bitwise_expression() {
    let (previous, _, _) = fixture_for_profile("1;", ScriptProfile::Exponentiation);
    for source in ["if (false) { ~1; }", "if (false) { 2 >>> 1; }"] {
        let (mut bytes, _, _) = fixture_for_profile(source, PROFILE);
        load_artifact(&bytes).unwrap();
        bytes[8..20].copy_from_slice(&previous[8..20]);
        assert_eq!(load_artifact(&bytes), Err(WireError::Incompatible));
    }
}
