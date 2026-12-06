//! Ordinary instruction additions for the combined rooted profile.

use super::{require, Binding, Check, Operand, Refusal, State, VerifierBudget, Work};
use crate::interp::{XS_METHOD_FLAG, XS_NAME_FLAG};
use crate::Opcode::{self, *};

pub(super) const METHOD_FLAGS: u8 = XS_NAME_FLAG | XS_METHOD_FLAG;

pub(super) fn has_width(op: Opcode) -> bool {
    matches!(
        op,
        XS_CODE_ARRAY
            | XS_CODE_AT
            | XS_CODE_INTEGER_2
            | XS_CODE_LESS
            | XS_CODE_NEW_PROPERTY_AT
            | XS_CODE_NULL
            | XS_CODE_PULL_LOCAL_1
            | XS_CODE_REFRESH_LOCAL_1
            | XS_CODE_RUN_TAIL_1
            | XS_CODE_STRING_2
            | XS_CODE_TRUE
    )
}

pub(super) fn width(op: Opcode, code: &[u8], pc: usize, end: usize) -> Check<usize> {
    Ok(match op {
        XS_CODE_ARRAY | XS_CODE_AT | XS_CODE_LESS | XS_CODE_NULL | XS_CODE_TRUE => 1,
        XS_CODE_PULL_LOCAL_1 | XS_CODE_REFRESH_LOCAL_1 | XS_CODE_RUN_TAIL_1 => 2,
        XS_CODE_INTEGER_2 | XS_CODE_NEW_PROPERTY_AT => 3,
        XS_CODE_STRING_2 => {
            require(pc + 3 <= end)?;
            3 + usize::from(u16::from_le_bytes([code[pc + 1], code[pc + 2]]))
        }
        _ => unreachable!("combined value opcode checked"),
    })
}

pub(super) fn string(payload: &[u8], budget: &mut VerifierBudget) -> Check {
    let (last, text) = payload.split_last().ok_or(Refusal::Malformed)?;
    budget.debit(Work::InputBytes, payload.len())?;
    require(*last == 0 && text.iter().all(|byte| (1..128).contains(byte)))
}

pub(super) fn transfer(op: Opcode, bytes: &[u8], operand: usize, state: &mut State) -> Check {
    match op {
        XS_CODE_ARRAY | XS_CODE_INTEGER_2 | XS_CODE_NULL | XS_CODE_TRUE => {
            state.push(Operand::Value)
        }
        XS_CODE_LESS => state.replace_values(2, Operand::Value),
        XS_CODE_AT => {
            require(state.peek(1)? == Operand::Value)?;
            state.pop(Operand::Value)?;
            state.push(Operand::Key)
        }
        XS_CODE_NEW_PROPERTY_AT => {
            require(bytes[1..] == [XS_CODE_INTEGER_1 as u8, 0])?;
            state.pop(Operand::Value)?;
            state.pop(Operand::Key)?;
            state.pop(Operand::Value)
        }
        XS_CODE_REFRESH_LOCAL_1 => require(*state.binding(operand)? == Binding::MutableLocal),
        _ => Err(Refusal::Incompatible),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combined(code: &[u8]) -> Check<Vec<u8>> {
        super::super::combined_metadata(code, 1, &mut VerifierBudget::new(100_000, 100_000))
    }

    #[test]
    fn computed_definition_requires_a_key_marker_and_zero_flags() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_ARRAY as u8,
            XS_CODE_DUB as u8,
            XS_CODE_INTEGER_1 as u8,
            0,
            XS_CODE_AT as u8,
            XS_CODE_INTEGER_2 as u8,
            0,
            16,
            XS_CODE_NEW_PROPERTY_AT as u8,
            XS_CODE_INTEGER_1 as u8,
            0,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(combined(&code).is_ok());
        let mut wrong_key = code.to_vec();
        wrong_key.remove(6);
        assert!(matches!(combined(&wrong_key), Err(Refusal::Malformed)));
        let mut wrong_flag = code;
        wrong_flag[12] = 1;
        assert!(matches!(combined(&wrong_flag), Err(Refusal::Malformed)));
        for verify in [
            super::super::rooted_metadata,
            super::super::root_driver_metadata,
        ] {
            assert!(matches!(
                verify(&code, 1, &mut VerifierBudget::new(100_000, 100_000)),
                Err(Refusal::Incompatible)
            ));
        }
    }

    #[test]
    fn wide_string_checks_length_within_entry_and_payload() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_STRING_2 as u8,
            2,
            0,
            b'A',
            0,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(combined(&code).is_ok());
        let mut wide = code;
        wide[4] = 1;
        assert!(matches!(combined(&wide), Err(Refusal::Malformed)));
        let mut embedded_zero = code;
        embedded_zero[5] = 0;
        assert!(matches!(combined(&embedded_zero), Err(Refusal::Malformed)));
    }

    #[test]
    fn mutable_local_allows_refresh_and_consuming_write() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_RESERVE_1 as u8,
            1,
            XS_CODE_NEW_LOCAL as u8,
            1,
            0,
            XS_CODE_INTEGER_1 as u8,
            0,
            XS_CODE_LET_LOCAL_1 as u8,
            1,
            XS_CODE_POP as u8,
            XS_CODE_REFRESH_LOCAL_1 as u8,
            1,
            XS_CODE_INTEGER_1 as u8,
            1,
            XS_CODE_PULL_LOCAL_1 as u8,
            1,
            XS_CODE_GET_LOCAL_1 as u8,
            1,
            XS_CODE_UNWIND_1 as u8,
            1,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        assert!(combined(&code).is_ok());
        let mut constant = code;
        constant[9] = XS_CODE_CONST_LOCAL_1 as u8;
        assert!(matches!(combined(&constant), Err(Refusal::Malformed)));
    }

    #[test]
    fn named_constructor_body_uses_the_nested_entry_end() {
        let code = [
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_CONSTRUCTOR_FUNCTION as u8,
            1,
            0,
            XS_CODE_CODE_1 as u8,
            6,
            XS_CODE_BEGIN_STRICT as u8,
            0,
            XS_CODE_INTEGER_1 as u8,
            7,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_END as u8,
            XS_CODE_FUNCTION_ENVIRONMENT as u8,
            XS_CODE_POP as u8,
            XS_CODE_SET_RESULT as u8,
            XS_CODE_RETURN as u8,
        ];
        let metadata = combined(&code).unwrap();
        assert_eq!(&metadata[..2], &[2, 0]);
        let mut script_return = code;
        script_return[12] = XS_CODE_RETURN as u8;
        assert!(matches!(combined(&script_return), Err(Refusal::Malformed)));
    }
}
