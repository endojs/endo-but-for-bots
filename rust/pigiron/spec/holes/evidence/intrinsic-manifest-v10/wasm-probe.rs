#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v10::{ScalarSlot, intrinsic, object, scalar_slot};

fn main() {
    assert_eq!(
        scalar_slot(intrinsic("Number.prototype").expect("canonical Number prototype")),
        Some(ScalarSlot::NumberData(0)),
        "INTRINSIC-V10-SHAPE-1"
    );
    assert!(
        object(intrinsic("Number").expect("canonical Number constructor"))
            .prototype
            .is_some()
    );
}
