#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v8 as v8;
use pigiron_intrinsic_manifest_v9 as v9;

// check: INTRINSIC-V9-ID-1
#[test]
fn exact_qualified_intrinsic_lookup() -> Result<(), &'static str> {
    for name in [
        " Math.pow",
        "Math.pow ",
        "%Math.pow%",
        "pow",
        "Math[\"pow\"]",
        "Math．pow",
        "Math.pow\u{feff}",
    ] {
        if v9::intrinsic(name).is_some() {
            return Err("specgraph assertion");
        }
    }
    for id in v8::objects() {
        let exact = id.name();
        for name in [format!(" {exact}"), format!("{exact} "), format!("%{exact}%")] {
            if v9::intrinsic(&name).is_some() {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-V9-SHAPE-1
#[test]
fn own_string_preserves_trailing_space_and_joiners() -> Result<(), &'static str> {
    let math = v9::intrinsic("Math").ok_or("Math missing")?;
    for text in ["pow ", "pow\t", "pow\u{200d}", "po\u{200d}w"] {
        let units: Vec<_> = text.encode_utf16().collect();
        if v9::own_string(math, &units).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-V9-GLOBALS-1
#[test]
fn predecessor_symbol_and_protected_lookup_preserve_spelling() -> Result<(), &'static str> {
    for symbol in v8::symbols() {
        let exact = symbol.name();
        for name in [
            format!(" {exact}"),
            format!("{exact} "),
            format!("@@{exact}"),
            format!("{exact}\u{feff}"),
        ] {
            if v9::symbol(&name) != v8::symbol(&name) {
                return Err("specgraph assertion");
            }
        }
    }

    for text in ["Math?.pow", "Math ", "globalThis ", "Function ", "eval "] {
        let units: Vec<_> = text.encode_utf16().collect();
        if v9::is_protected(&units) != v8::is_protected(&units) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
