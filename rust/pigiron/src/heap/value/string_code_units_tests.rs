#![forbid(unsafe_code)]

// Exercise the selected codec independently of the manifest row builder.
use super::{decode_value_for_profile, encode_value, Native, Value};
use crate::program_wire::ScriptProfile;

const FROM_CHAR_CODE: &[u8] = b"\x07\x11String.fromCharCode";
const SLICE: &[u8] = b"\x07\x11String.prototype.slice";
const MAP: &[u8] = b"\x07\x01";
const REGEXP: &[u8] = b"\x07\x11RegExp";

// check: INTRINSIC-STRING-ID-1, INTRINSIC-STRING-SHAPE-1
#[test]
fn scm_04_profiled_native_reference_records() -> Result<(), &'static str> {
    let profile = |number| ScriptProfile::from_id(number).ok_or("specgraph assertion");
    let current = profile(45)?;
    let regexp = decode_value_for_profile(REGEXP, profile(43)?)
        .map_err(|_| "predecessor RegExp decode failed")?;
    let mut both = Vec::new();
    for (name, record) in [
        ("String.fromCharCode", FROM_CHAR_CODE),
        ("String.prototype.slice", SLICE),
    ] {
        let decoded =
            decode_value_for_profile(record, current).map_err(|_| "specgraph assertion")?;
        let Value::Native(native) = decoded else {
            return Err("specgraph assertion");
        };
        if native.manifest_id().map(|id| id.name()) != Some(name)
            || encode_value(&decoded) != record
        {
            return Err("specgraph assertion");
        }
        both.push(decoded);
        let mut invalid_utf8 = record.to_vec();
        invalid_utf8[2] = 0xff;
        let mut terminal_nul = record.to_vec();
        terminal_nul.push(0);
        let bom = [&record[..2], &[0xef, 0xbb, 0xbf], &record[2..]].concat();
        let mut unknown_selector = record.to_vec();
        unknown_selector[1] = 0x12;
        for miss in [
            &[0x07, 0x11][..],
            &invalid_utf8,
            &terminal_nul,
            &bom,
            &[0x07, 0x12],
            &unknown_selector,
        ] {
            if decode_value_for_profile(miss, current).is_ok() {
                return Err("specgraph assertion");
            }
        }
        for number in 1..45 {
            if let Some(prior) = ScriptProfile::from_id(number) {
                if decode_value_for_profile(record, prior).is_ok() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    if both[0] == both[1] {
        return Err("specgraph assertion");
    }
    for number in [43, 44, 45] {
        let selected = profile(number)?;
        if decode_value_for_profile(MAP, selected).ok() != Some(Value::Native(Native::Map))
            || decode_value_for_profile(REGEXP, selected).ok().as_ref() != Some(&regexp)
            || encode_value(&regexp) != REGEXP
            || encode_value(&Value::Native(Native::Map)) != MAP
        {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
