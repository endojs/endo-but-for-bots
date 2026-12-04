#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn intrinsic_rejects_decorated_names() -> Result<(), &'static str> {
    for &id in current::objects() {
        for changed in [
            format!("{} ", id.name()),
            format!("globalThis.{}", id.name()),
        ] {
            if current::intrinsic(&changed)
                != current::objects()
                    .iter()
                    .copied()
                    .find(|id| id.name() == changed)
            {
                return Err("specgraph assertion");
            }
        }
    }
    Ok(())
}

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_space_and_low_surrogate() -> Result<(), &'static str> {
    let proxy: Vec<_> = "Proxy".encode_utf16().collect();
    let padded: Vec<_> = [0x20].into_iter().chain(proxy.iter().copied()).collect();
    let unpaired: Vec<_> = proxy.into_iter().chain([0xdc00]).collect();
    for input in [padded, unpaired] {
        if current::is_protected(&input) != previous::is_protected(&input) {
            return Err("specgraph assertion");
        }
    }
    Ok(())
}
