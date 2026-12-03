#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v22 as v22;

// check: INTRINSIC-TA-SET-API-1
#[test]
fn own_string_preserves_exact_utf16_keys() -> Result<(), &'static str> {
    for (owner, name) in [
        ("TypedArray.prototype.set", "length"),
        ("TypedArray.prototype.set", "name"),
        ("TypedArray.prototype", "set"),
    ] {
        let owner = v22::intrinsic(owner).ok_or("specgraph assertion")?;
        let canonical: Vec<_> = name.encode_utf16().collect();
        let descriptor = v22::own_string(owner, &canonical).ok_or("specgraph assertion")?;
        if descriptor.key != v22::Key::String(name) {
            return Err("specgraph assertion");
        }

        for whitespace in [0x0020, 0x00a0] {
            let mut leading = canonical.clone();
            leading.insert(0, whitespace);
            let mut trailing = canonical.clone();
            trailing.push(whitespace);
            for key in [leading, trailing] {
                if v22::own_string(owner, &key).is_some() {
                    return Err("specgraph assertion");
                }
            }
        }

        for position in 0..canonical.len() {
            for high_bits in [0x0100, 0xd800] {
                let mut key = canonical.clone();
                key[position] |= high_bits;
                if v22::own_string(owner, &key).is_some() {
                    return Err("specgraph assertion");
                }
            }
        }
    }
    Ok(())
}
