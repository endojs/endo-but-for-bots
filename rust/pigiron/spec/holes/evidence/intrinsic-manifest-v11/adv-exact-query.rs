#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v11::{intrinsic, is_protected, own_string, symbol};

const ASSERTION: &str = "specgraph assertion";

// check: INTRINSIC-V11-ID-1
#[test]
fn intrinsic_names_reject_right_padding_leading_nul_and_trailing_bom() -> Result<(), &'static str> {
    if intrinsic("Set").is_some()
        && intrinsic("Set ").is_none()
        && intrinsic("\0Set").is_none()
        && intrinsic("Set\u{feff}").is_none()
    {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn property_names_retain_the_full_utf16_code_unit() -> Result<(), &'static str> {
    let set = intrinsic("Set").ok_or(ASSERTION)?;
    let length = [0x006c, 0x0065, 0x006e, 0x0067, 0x0074, 0x0068];
    let colliding_low_byte = [0x016c, 0x0065, 0x006e, 0x0067, 0x0074, 0x0068];
    if own_string(set, &length).is_some() && own_string(set, &colliding_low_byte).is_none() {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn property_names_reject_leading_nul_and_predecessor_padding() -> Result<(), &'static str> {
    let set = intrinsic("Set").ok_or(ASSERTION)?;
    let object = intrinsic("Object").ok_or(ASSERTION)?;
    let key = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    if own_string(set, &key("\0length")).is_none()
        && own_string(object, &key("length")).is_some()
        && own_string(object, &key("length\0")).is_none()
        && own_string(object, &key(" length")).is_none()
    {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

// check: INTRINSIC-V11-SHAPE-1
#[test]
fn symbol_names_reject_right_padding_and_leading_nul() -> Result<(), &'static str> {
    if symbol("species").is_some() && symbol("species ").is_none() && symbol("\0species").is_none()
    {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}

// check: INTRINSIC-V11-GLOBALS-1
#[test]
fn protected_names_reject_leading_nul_and_fullwidth_spellings() -> Result<(), &'static str> {
    let name = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    if is_protected(&name("Set"))
        && is_protected(&name("Array"))
        && !is_protected(&name("\0Set"))
        && !is_protected(&name("\0Array"))
        && !is_protected(&name("Ｓｅｔ"))
    {
        Ok(())
    } else {
        Err(ASSERTION)
    }
}
