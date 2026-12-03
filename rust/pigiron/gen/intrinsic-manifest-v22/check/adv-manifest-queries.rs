#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v21 as v21;
use pigiron_intrinsic_manifest_v22 as v22;

// check: INTRINSIC-TA-SET-API-1
#[test]
fn callable_symbol_lookup_is_own_only() -> Result<(), &'static str> {
    let method = v22::intrinsic("TypedArray.prototype.set").ok_or("specgraph assertion")?;
    let parent = v22::intrinsic("Function.prototype").ok_or("specgraph assertion")?;
    let symbol = v22::symbol("hasInstance").ok_or("specgraph assertion")?;
    if v22::own_symbol(parent, symbol).is_some() && v22::own_symbol(method, symbol).is_none() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-TA-SET-ID-1
#[test]
fn retains_protected_arguments_query() -> Result<(), &'static str> {
    let name: Vec<_> = "arguments".encode_utf16().collect();
    if v22::is_protected(&name) == v21::is_protected(&name) {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-TA-SET-API-1
#[test]
fn callable_string_lookup_requires_complete_key() -> Result<(), &'static str> {
    let method = v22::intrinsic("TypedArray.prototype.set").ok_or("specgraph assertion")?;
    let short_key: Vec<_> = "len".encode_utf16().collect();
    if v22::own_string(method, &short_key).is_none() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: INTRINSIC-TA-SET-API-1
#[test]
fn intrinsic_lookup_does_not_trim_whitespace() -> Result<(), &'static str> {
    if v22::intrinsic(" TypedArray.prototype.set").is_none()
        && v22::intrinsic("TypedArray.prototype.set\u{a0}").is_none()
    {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
