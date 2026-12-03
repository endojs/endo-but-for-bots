#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17::{Key, intrinsic, objects, own_string};

// check: INTRINSIC-V17-ID-1, INTRINSIC-V17-SHAPE-1
#[test]
fn identity_and_property_queries_preserve_boundary_code_units() -> Result<(), &'static str> {
    let identities_are_exact = objects().iter().copied().all(|id| {
        let name = id.name();
        intrinsic(name) == Some(id)
            && [
                format!(" {name}"),
                format!("{name} "),
                format!("\u{feff}{name}"),
                format!("{name}\u{feff}"),
            ]
            .iter()
            .all(|variant| intrinsic(variant).is_none())
    });
    let properties_are_exact = objects().iter().copied().all(|id| {
        pigiron_intrinsic_manifest_v17::object(id)
            .own
            .iter()
            .all(|entry| {
                let Key::String(name) = entry.key else {
                    return true;
                };
                let name: Vec<_> = name.encode_utf16().collect();
                own_string(id, &name) == Some(entry)
                    && [0x20, 0xfeff, 0xd800].into_iter().all(|extra| {
                        let mut prefix = name.clone();
                        prefix.insert(0, extra);
                        let mut suffix = name.clone();
                        suffix.push(extra);
                        own_string(id, &prefix).is_none() && own_string(id, &suffix).is_none()
                    })
            })
    });
    if identities_are_exact && properties_are_exact {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
