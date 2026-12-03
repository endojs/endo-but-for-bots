#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17::{intrinsic, own_string};

// check: INTRINSIC-V17-SHAPE-1
#[test]
fn method_name_property_is_case_sensitive() -> Result<(), &'static str> {
    let id = intrinsic("AsyncGenerator.prototype.next").expect("canonical method");
    let key = |name: &str| name.encode_utf16().collect::<Vec<_>>();
    if own_string(id, &key("Name")).is_none() && own_string(id, &key("name")).is_some() {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
