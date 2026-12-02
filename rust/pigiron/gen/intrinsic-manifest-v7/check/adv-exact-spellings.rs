#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v7::{intrinsic, own_string, Key, Property, Value};

// check: INTRINSIC-V7-ID-1
#[test]
fn rejects_trailing_bom_in_intrinsic_name() -> Result<(), &'static str> {
    if intrinsic("Math").is_some_and(|id| id.name() == "Math")
        && intrinsic("Math\u{feff}").is_none()
    {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-V7-SHAPE-1
#[test]
fn rejects_trailing_bom_in_own_string_key() -> Result<(), &'static str> {
    let math = intrinsic("Math").ok_or("specgraph assertion")?;
    let pi: Vec<_> = "PI".encode_utf16().collect();
    let pi_with_bom: Vec<_> = "PI\u{feff}".encode_utf16().collect();
    let exact = own_string(math, &pi).is_some_and(|descriptor| {
        descriptor.key == Key::String("PI")
            && descriptor.property
                == Property::Data {
                    value: Value::NumberBits(0x4009_21fb_5444_2d18),
                    writable: false,
                }
            && !descriptor.enumerable
            && !descriptor.configurable
    });
    if exact && own_string(math, &pi_with_bom).is_none() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
