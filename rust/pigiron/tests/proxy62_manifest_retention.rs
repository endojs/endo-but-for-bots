#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::ptr::from_ref;

use pigiron_intrinsic_manifest_v29 as manifest;
use pigiron_intrinsic_manifest_v29::Key;

// check: INTRINSIC-PROVIDER-STORAGE-1, PROXY-INTRINSICS-1
#[test]
fn profile62_manifest_retention_diagnostic() {
    let ids = manifest::objects();
    assert_eq!(ids.len(), 249);
    assert_eq!(manifest::initial_globals().len(), 33);
    for &id in ids {
        assert_eq!(manifest::intrinsic(id.name()), Some(id));
        manifest::scalar_slot(id);
        for row in manifest::object(id).own {
            match row.key {
                Key::String(name) => {
                    let units: Vec<_> = name.encode_utf16().collect();
                    assert_eq!(manifest::own_string(id, &units), Some(row));
                }
                Key::Symbol(symbol) => {
                    assert_eq!(manifest::own_symbol(id, symbol), Some(row));
                }
            }
        }
    }

    let object = manifest::intrinsic("Object").unwrap();
    let baseline = *manifest::object(object);
    let species = manifest::symbol("species").unwrap();
    let proxy: Vec<_> = "Proxy".encode_utf16().collect();
    assert!(manifest::is_protected(&proxy));
    let mut addresses = HashSet::new();

    for window in 1..=2 {
        for query in (window - 1) * 1024..window * 1024 {
            let rejected = format!("__pigiron_manifest_probe_{query}");
            let units: Vec<_> = rejected.encode_utf16().collect();
            assert!(manifest::intrinsic(&rejected).is_none());
            assert!(manifest::symbol(&rejected).is_none());
            assert!(!manifest::is_protected(&units));
            assert!(manifest::own_string(object, &units).is_none());
            assert!(manifest::own_symbol(object, species).is_none());

            let row = manifest::object(manifest::intrinsic("Object").unwrap());
            assert_eq!(*row, baseline);
            addresses.insert(from_ref(row));
        }
        // Pointer counts are diagnostic. The provider's retained representation
        // and query paths establish the bound for this candidate.
        eprintln!(
            "after {} warm Object probes: {} observed record addresses",
            window * 1024,
            addresses.len()
        );
    }
}
