#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v29 as previous;
use pigiron_intrinsic_manifest_v30 as current;

// check: INTRINSIC-OBJENUM-PROTECT-1
#[test]
fn protection_preserves_multicode_unit_token_boundaries() -> Result<(), &'static str> {
    for name in previous::initial_globals()
        .iter()
        .map(|recipe| recipe.name)
        .chain(["eval", "Function", "Proxy"])
    {
        for delimiter in ["--", "::", "\r\n", "\r\n\r\n", "\\\"\n"] {
            for spelling in [format!("{delimiter}{name}"), format!("{name}{delimiter}")] {
                let input: Vec<_> = spelling.encode_utf16().collect();
                if current::is_protected(&input) != previous::is_protected(&input) {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
