#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v14 as manifest;

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn promise_string_properties_require_exact_utf16_units() -> Result<(), &'static str> {
    let promise = manifest::intrinsic("Promise").ok_or("missing Promise identity")?;
    for key in [" allSettled", "any ", "\u{0161}ny", "an\u{200d}y", ""] {
        let units: Vec<_> = key.encode_utf16().collect();
        if manifest::own_string(promise, &units).is_some() {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}

// check: INTRINSIC-V14-SHAPE-1
#[test]
fn own_string_lookup_excludes_inherited_methods() -> Result<(), &'static str> {
    let any = manifest::intrinsic("Promise.any").ok_or("missing Promise.any identity")?;
    let apply: Vec<_> = "apply".encode_utf16().collect();
    let prototype = manifest::object(any)
        .prototype
        .ok_or("missing function prototype")?;
    if manifest::own_string(prototype, &apply).is_none()
        || manifest::own_string(any, &apply).is_some()
    {
        return Err("specgraph assertion");
    }
    Ok(())
}
