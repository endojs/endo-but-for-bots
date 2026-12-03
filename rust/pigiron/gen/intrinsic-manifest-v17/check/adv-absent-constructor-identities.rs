#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v17::intrinsic;

// check: INTRINSIC-V17-ID-1
#[test]
fn async_iteration_has_no_bare_constructor_identity() -> Result<(), &'static str> {
    if ["AsyncIterator", "AsyncGenerator", "AsyncGeneratorFunction"]
        .iter()
        .all(|name| intrinsic(name).is_none())
    {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
